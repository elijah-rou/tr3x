use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use pulldown_cmark::{Event as Markdown, Tag};
use t3client::env::Env;
use t3client::projection::ThreadState;

use crate::chat::{GREEN, RESET, fit, one_line};
use crate::panel;
use crate::picker::{Item, Menu, split_row};
use crate::render::{code_source, markdown_events};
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
            row.label = format!("{} {}", self.kind.symbols().1, one_line(&self.text));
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

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let mut choices = sources(state);
    choices.push(Source {
        kind: Kind::Link,
        text: "Copy thread link".into(),
    });
    let rows = choices
        .iter()
        .enumerate()
        .map(|(i, source)| source.item(i, selection.native()))
        .collect();
    let mut menu = Menu::new(rows, None);
    let index = selection
        .select("Copy", &["Search text"], &mut menu, "Copy", |i| {
            (client.id(), state.thread_id(), &choices[i])
        })
        .await?;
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
    use unicode_width::UnicodeWidthStr;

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
    fn only_the_bare_command_opens_the_picker() {
        assert!(crate::actions::handles("copy"));
        assert!(!crate::actions::handles("copy a.txt b.txt"));
        assert!(!crate::actions::handles("copy/log"));
    }
}
