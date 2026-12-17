use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, MouseEventKind};
use futures_util::StreamExt;
use pulldown_cmark::{Event as Markdown, Tag};
use t3client::env::Env;
use t3client::projection::ThreadState;
use t3client::transcript::plain;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::chat::{BLUE, BOLD, DIM, GREEN, RESET, fit, one_line};
use crate::panel;
use crate::picker::{INVERSE, Item, Menu, MenuKey};
use crate::render::{code_source, markdown_events, visible_width};
use crate::term::out;

#[derive(Hash)]
enum Kind {
    User,
    Assistant,
    Command,
    Code(String),
    Link,
}

impl Kind {
    fn symbols(&self) -> (&'static str, &'static str) {
        match self {
            Self::User => ("person", "›"),
            Self::Assistant => ("star", "✦"),
            Self::Command => ("terminal", "$"),
            Self::Code(_) => ("code", "<>"),
            Self::Link => ("link", "↗"),
        }
    }

    fn keywords(&self) -> &str {
        match self {
            Self::User => "you user",
            Self::Assistant => "assistant ai",
            Self::Command => "command",
            Self::Code(lang) => lang,
            Self::Link => "link",
        }
    }
}

#[derive(Hash)]
struct Source {
    kind: Kind,
    text: String,
}

fn split_row(text: &str, limit: usize) -> (&str, &str) {
    let (mut width, mut space) = (0, 0);
    for (i, cluster) in text.grapheme_indices(true) {
        if cluster == "\n" || cluster == "\r\n" {
            return text.split_at(i);
        }
        if cluster == " " {
            space = i;
        }
        width += cluster.width();
        if width > limit && i > 0 {
            let end = if space > 0 && !text[..space].trim().is_empty() {
                space
            } else {
                i
            };
            return text.split_at(end);
        }
    }
    (text, "")
}

fn preview_lines(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for mut line in plain(&text.replace('\t', "    ")).lines() {
        loop {
            let (head, tail) = split_row(line, width);
            lines.push(head.to_string());
            line = tail.trim_start_matches(' ');
            if line.is_empty() {
                break;
            }
        }
    }
    lines
}

impl Source {
    fn item(&self, index: usize, native: bool) -> Item {
        let mut row = Item::new(index.to_string(), "");
        if native {
            let (head, tail) = split_row(self.text.trim(), 48);
            row.label = one_line(head);
            row.detail = fit(&one_line(tail), 80);
            row.rex_icon = Some(self.kind.symbols().0);
            if let Kind::Code(lang) = &self.kind {
                row.detail = if row.detail.is_empty() {
                    lang.clone()
                } else if lang.is_empty() {
                    row.detail
                } else {
                    format!("{lang} · {}", row.detail)
                };
            }
        } else {
            row.label = one_line(&self.text);
            row.detail = self.kind.keywords().into();
        }
        if row.label.is_empty() {
            row.label = "…".into();
        }
        row
    }
}

fn sources(state: &ThreadState) -> Vec<Source> {
    let mut choices = Vec::new();
    for item in state.items().into_iter().rev() {
        if item["streaming"] == true {
            continue;
        }
        let kind = match item["type"].as_str() {
            Some("command_execution") => {
                if let Some(input) = item["input"].as_str().filter(|s| !s.is_empty()) {
                    choices.push(Source {
                        kind: Kind::Command,
                        text: input.to_string(),
                    });
                }
                continue;
            }
            Some("user_message") => Kind::User,
            Some("assistant_message") => Kind::Assistant,
            _ => continue,
        };
        let Some(text) = item["text"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let mut events = markdown_events(text);
        while let Some(event) = events.next() {
            if let Markdown::Start(Tag::CodeBlock(kind)) = event {
                let (lang, body) = code_source(kind, &mut events);
                if !body.is_empty() {
                    choices.push(Source {
                        kind: Kind::Code(fit(&one_line(lang.as_deref().unwrap_or("")), 20)),
                        text: body,
                    });
                }
            }
        }
        choices.push(Source {
            kind,
            text: text.to_string(),
        });
    }
    choices
}

pub fn sequence(text: &str) -> Result<String> {
    ensure!(!text.is_empty(), "Nothing to copy");
    ensure!(
        text.len() <= 1024 * 1024,
        "Selection exceeds the 1 MiB copy limit"
    );
    Ok(format!("\x1b]52;c;{}\x07", STANDARD.encode(text)))
}

pub async fn send(text: &str) -> Result<()> {
    out(&sequence(text)?);
    out(&format!("\r\n  {GREEN}✓ Sent to Rex clipboard{RESET}"));
    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
    Ok(())
}

#[derive(Default)]
struct Preview {
    current: Option<(usize, usize)>,
    body: Vec<String>,
    filter: String,
    offset: usize,
    page: usize,
    list_width: usize,
    list_end: u16,
}

impl Preview {
    fn lines(
        &mut self,
        choices: &[Source],
        menu: &mut Menu,
        top: u16,
        width: usize,
        height: usize,
    ) -> Vec<String> {
        let shown = menu.shown();
        let Some(&selected) = shown.get(menu.selected) else {
            menu.set_clicks(Vec::new());
            return vec![format!("{DIM}No matches{RESET}")];
        };
        let split = width >= 90;
        let list_height = if split || height < 4 {
            height
        } else {
            (height / 2).min(10)
        };
        self.list_width = if split { width * 2 / 5 } else { width };
        self.list_end = top + list_height as u16;
        let start = (menu.selected + 1).saturating_sub(list_height);
        let mut clicks = Vec::new();
        let mut list = Vec::new();
        for (n, &i) in shown.iter().skip(start).take(list_height).enumerate() {
            let symbol = choices[i].kind.symbols().1;
            let title = fit(&menu.items[i].label, self.list_width - 3);
            let line = if i == selected {
                format!("{BOLD}{INVERSE}{symbol:>2} {title}{RESET}")
            } else {
                format!("{BLUE}{symbol:>2}{RESET} {title}")
            };
            clicks.push((top + n as u16, i));
            list.push(line);
        }
        menu.set_clicks(clicks);
        if !split && height < 4 {
            return list;
        }
        let room = if split {
            width - self.list_width - 3
        } else {
            width
        };
        self.page = if split {
            height
        } else {
            height - list_height - 1
        };
        let changed = self.current != Some((selected, room));
        if changed {
            self.current = Some((selected, room));
            self.body = preview_lines(&choices[selected].text, room);
        }
        if changed || self.filter != menu.filter {
            self.filter.clone_from(&menu.filter);
            self.offset = self
                .filter
                .split_whitespace()
                .next_back()
                .and_then(|word| {
                    let term = word.to_lowercase();
                    self.body
                        .iter()
                        .position(|line| line.to_lowercase().contains(&term))
                })
                .unwrap_or_default()
                .saturating_sub(self.page / 3);
        }
        self.offset = self.offset.min(self.body.len().saturating_sub(self.page));
        let body = self.body.iter().skip(self.offset).take(self.page);
        if !split {
            list.resize(list_height, String::new());
            list.push(format!("{DIM}{}{RESET}", "─".repeat(width)));
            list.extend(body.cloned());
            return list;
        }
        list.resize(height, String::new());
        let mut body = body;
        for line in &mut list {
            let gap = self.list_width.saturating_sub(visible_width(line));
            line.push_str(&" ".repeat(gap));
            line.push_str(&format!(" {DIM}│{RESET} "));
            if let Some(text) = body.next() {
                line.push_str(text);
            }
        }
        list
    }

    fn respond(&mut self, menu: &mut Menu, event: Event, size: (usize, u16)) -> MenuKey {
        let page = self.page.saturating_sub(1).max(1);
        match event {
            Event::Key(k) if k.kind != KeyEventKind::Release => match k.code {
                KeyCode::PageDown => self.offset = self.offset.saturating_add(page),
                KeyCode::PageUp => self.offset = self.offset.saturating_sub(page),
                KeyCode::Home => self.offset = 0,
                KeyCode::End => self.offset = self.body.len(),
                _ => return panel::respond(menu, event, size),
            },
            Event::Mouse(m)
                if usize::from(m.column) >= self.list_width + 2 || m.row >= self.list_end =>
            {
                match m.kind {
                    MouseEventKind::ScrollDown => self.offset = self.offset.saturating_add(3),
                    MouseEventKind::ScrollUp => self.offset = self.offset.saturating_sub(3),
                    _ => {}
                }
            }
            _ => return panel::respond(menu, event, size),
        }
        MenuKey::Moved
    }
}

async fn expanded(choices: &[Source]) -> Result<Option<usize>> {
    let rows = choices
        .iter()
        .enumerate()
        .map(|(i, s)| s.item(i, false))
        .collect();
    let mut menu = Menu::new(rows, None);
    let mut preview = Preview::default();
    let _screen = panel::Screen::enter()?;
    let _keys = crate::scheme::keys();
    let mut input = EventStream::new();
    loop {
        let size = panel::draw_with(
            "Copy from thread",
            &["PgUp/PgDn scroll text"],
            &mut menu,
            "Copy",
            |menu, top, width, height| preview.lines(choices, menu, top, width, height),
        )?;
        let event = input.next().await.context("Input closed")??;
        match preview.respond(&mut menu, event, size) {
            MenuKey::Chose(id) => return Ok(Some(id.parse()?)),
            MenuKey::Close => return Ok(None),
            MenuKey::Moved => {}
        }
    }
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let mut choices = sources(state);
    choices.push(Source {
        kind: Kind::Link,
        text: "Copy thread link".into(),
    });
    let index = if selection.native() {
        let mut expand = Item::new("expand", "Expand preview…");
        expand.rex_icon = Some("document");
        let mut rows = vec![expand];
        rows.extend(choices.iter().enumerate().map(|(i, s)| s.item(i, true)));
        let mut menu = Menu::new(rows, None);
        let selected = selection
            .select("Copy", &["Search text"], &mut menu, "Copy", |i| {
                (
                    client.id(),
                    state.thread_id(),
                    i.checked_sub(1).map(|at| &choices[at]),
                )
            })
            .await?;
        match selected {
            None => return Ok(()),
            Some(0) => expanded(&choices).await?,
            Some(n) => Some(n - 1),
        }
    } else {
        expanded(&choices).await?
    };
    if let Some(index) = index {
        let choice = choices.swap_remove(index);
        let text = if matches!(choice.kind, Kind::Link) {
            let config = client.server_config().await.ok();
            crate::link::thread(config.as_ref(), client.id(), state.thread_id())
        } else {
            choice.text
        };
        send(&text).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_source_before_wrapping_highlighting_or_trimming() {
        let body = "fn test() {\n\tprintln!(\"✓\");  \n}\n\n";
        let markdown = format!("First\n~~~~rust\n{body}~~~~\n\n    echo second\n");
        let thread = ThreadState::from_snapshot(&json!({"projection":{
            "thread":{"id":"t"},
            "turnItems":[
                {"type":"command_execution","input":"echo one\necho two","output":"result"},
                {"type":"user_message","text":"inline `x`"},
                {"type":"assistant_message","text":markdown},
                {"type":"assistant_message","streaming":true,"text":"incomplete"},
                {"type":"reasoning","text":"internal"}
            ]
        }}))
        .unwrap();
        let list = sources(&thread);
        assert_eq!(list.len(), 5);
        assert_eq!(list[0].text, body);
        assert_eq!(list[1].text, "echo second\n");
        assert_eq!(list[2].text, markdown);
        assert_eq!(list[3].text, "inline `x`");
        assert_eq!(list[4].text, "echo one\necho two");
        let osc = sequence(body).unwrap();
        assert_eq!(
            STANDARD
                .decode(
                    osc.strip_prefix("\x1b]52;c;")
                        .unwrap()
                        .strip_suffix('\x07')
                        .unwrap()
                )
                .unwrap(),
            body.as_bytes()
        );
    }

    #[test]
    fn untrusted_text_cannot_issue_terminal_commands() {
        let payload = "hello\x1b]52;c;AA\x07world";
        let choice = Source {
            kind: Kind::Command,
            text: payload.into(),
        };
        for native in [true, false] {
            let row = choice.item(0, native);
            assert!(!row.label.contains(char::is_control));
            assert!(!row.detail.contains(char::is_control));
        }
        assert_eq!(sequence(payload).unwrap().matches('\x1b').count(), 1);
        assert!(sequence("").is_err());
        assert!(sequence(&"x".repeat(1024 * 1024 + 1)).is_err());
    }

    #[test]
    fn native_rows_lead_with_content_and_continue_without_losing_a_word() {
        for (kind, icon) in [
            (Kind::User, "person"),
            (Kind::Assistant, "star"),
            (Kind::Command, "terminal"),
            (Kind::Code("rust".into()), "code"),
        ] {
            let source = Source {
                kind,
                text: "  First meaningful line\nSecond line\n".into(),
            };
            let item = source.item(0, true);
            assert_eq!(item.label, "First meaningful line");
            assert_eq!(item.rex_icon, Some(icon));
            assert!(item.detail.ends_with("Second line"));
            assert!(item.section.is_none());
        }
        for text in ["one word ".repeat(15), "界".repeat(52), "👩‍💻".repeat(31)] {
            let (head, tail) = split_row(&text, 48);
            assert!(head.width() <= 48);
            assert!(!head.is_empty() && !tail.is_empty());
            assert_eq!(head.to_string() + tail, text);
        }
    }

    #[test]
    fn expanded_search_uses_the_entire_text_and_limits_clicks_to_the_list() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent};
        let choices = [
            Source {
                kind: Kind::User,
                text: "Short".into(),
            },
            Source {
                kind: Kind::Assistant,
                text: format!("{}Last sentence", "Long line\n".repeat(50)),
            },
        ];
        let mut menu = Menu::new(
            choices
                .iter()
                .enumerate()
                .map(|(i, s)| s.item(i, false))
                .collect(),
            None,
        );
        menu.filter = "sentence".into();
        let mut preview = Preview::default();
        for (width, height) in [(12, 2), (24, 8), (90, 6), (150, 30)] {
            let frame = preview.lines(&choices, &mut menu, 3, width, height);
            assert!(frame.len() <= height);
            assert!(frame.iter().all(|l| visible_width(l) <= width));
            assert_eq!(menu.click(3).as_deref(), Some("1"));
            assert_eq!(menu.click(4), None);
        }
        assert!(preview.offset > 0);
        let click = |column| {
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row: 3,
                modifiers: KeyModifiers::NONE,
            })
        };
        assert!(matches!(
            preview.respond(&mut menu, click(90), (150, 34)),
            MenuKey::Moved
        ));
        assert!(
            matches!(preview.respond(&mut menu, click(10), (150,34)), MenuKey::Chose(id) if id == "1")
        );
        preview.respond(&mut menu, Event::Key(KeyCode::End.into()), (150, 34));
        assert!(
            preview
                .lines(&choices, &mut menu, 3, 150, 30)
                .join("")
                .contains("Last sentence")
        );
        menu.filter.clear();
        preview.lines(&choices, &mut menu, 3, 150, 30);
        assert_eq!(preview.offset, 0);
    }

    #[test]
    fn wrapped_preview_preserves_clusters_and_indentation_without_splitting_words() {
        assert_eq!(preview_lines("a small screen", 10), ["a small", "screen"]);
        assert_eq!(
            preview_lines("\treturn 64\n\n👩‍💻👩‍💻👩‍💻", 12),
            ["    return", "64", "", "👩‍💻👩‍💻👩‍💻"]
        );
        assert_eq!(preview_lines("👩‍💻👩‍💻👩‍💻", 4), ["👩‍💻👩‍💻", "👩‍💻"]);
        assert!(
            preview_lines("x\u{1b}]52;c;AA\u{7}", 20)
                .iter()
                .all(|l| !l.contains(char::is_control))
        );
    }

    #[test]
    fn only_the_bare_command_opens_the_picker() {
        assert!(crate::actions::handles("copy"));
        assert!(!crate::actions::handles("copy a.txt b.txt"));
        assert!(!crate::actions::handles("copy/log"));
    }
}
