use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Context, Result};
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use futures_util::StreamExt;
use serde_json::json;
use t3client::env::Env;
use t3client::projection::ThreadState;

use crate::chat::{BLUE, BOLD, DIM, RESET, fit, one_line};
use crate::icons::Painter;
use crate::picker::{Item, Menu, MenuKey};
use crate::term::out;

#[derive(Default, clap::Args)]
pub struct Selection {
    #[arg(long, conflicts_with = "choice")]
    pub items: bool,
    #[arg(long)]
    pub(crate) choice: Option<String>,
    #[arg(long, requires_all = ["choice", "block"])]
    focus_after_picker: bool,
}

const MAX_PALETTE_BYTES: usize = 512 * 1024;
const MAC_PICKER_DISMISSAL: std::time::Duration = std::time::Duration::from_millis(300);

pub(crate) fn palette_prompt(
    title: &str,
    summary: &[&str],
    items: &[Item],
    verb: &str,
    key: impl Fn(usize, &Item) -> String,
) -> Option<String> {
    if items.is_empty() || items.len() > crate::rex::PROMPT_ITEMS {
        return None;
    }
    let rows: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut item = json!({
                "id": key(i, row),
                "title": one_line(&row.label),
                "subtitle": one_line(&row.detail),
                "detail": one_line(row.trailing.text()),
            });
            if let Some(icon) = row.rex_icon {
                item["icon"] = json!(icon);
            }
            item
        })
        .collect();
    let summary = one_line(&summary.join(" · "));
    let hint = if summary.is_empty() {
        "Type to filter".into()
    } else {
        fit(&summary, 160)
    };
    let data =
        json!({"title": title, "placeholder": hint, "confirm": verb, "items": rows}).to_string();
    (data.len() <= MAX_PALETTE_BYTES).then_some(data)
}

impl Selection {
    pub fn native(&self) -> bool {
        self.items || self.choice.is_some()
    }

    pub async fn select<T: Hash>(
        &self,
        title: &str,
        summary: &[&str],
        menu: &mut Menu,
        verb: &str,
        identity: impl Fn(usize) -> T,
    ) -> Result<Option<usize>> {
        let key = |i: usize, row: &Item| {
            let mut h = DefaultHasher::new();
            (&row.id, identity(i)).hash(&mut h);
            format!("{}:{:016x}", row.id, h.finish())
        };
        if self.items {
            let prompt = palette_prompt(title, summary, &menu.items, verb, key);
            println!("{}", prompt.as_deref().unwrap_or("null"));
            return Ok(None);
        }
        if let Some(choice) = &self.choice {
            let id = choice.split_once(':').context("Invalid palette choice")?.0;
            let at = menu
                .items
                .iter()
                .enumerate()
                .position(|(i, row)| row.id == id && key(i, row) == *choice)
                .context("The selection changed. Open the palette again.")?;
            return Ok(Some(at));
        }
        Ok(pick(title, summary, menu, verb).await?.map(|id| {
            menu.items
                .iter()
                .position(|row| row.id == id)
                .expect("selected item belongs to the menu")
        }))
    }
}

type ThreadPicker = for<'a> fn(
    &'a Env,
    &'a ThreadState,
    &'a Selection,
) -> futures_util::future::LocalBoxFuture<'a, Result<()>>;

#[derive(Clone, Copy)]
pub enum Handler {
    Thread(ThreadPicker),
    Dashboard(fn() -> futures_util::future::LocalBoxFuture<'static, Result<()>>),
}

#[derive(Clone, Copy)]
pub struct View {
    pub name: &'static str,
    title: &'static str,
    handler: Handler,
}

impl std::str::FromStr for View {
    type Err = anyhow::Error;

    fn from_str(name: &str) -> Result<Self> {
        Self::find(name).with_context(|| format!("Unknown panel {name}"))
    }
}

impl View {
    pub fn find(name: &str) -> Option<Self> {
        crate::actions::ALL.iter().find_map(|action| {
            let ["panel", id] = action.args else {
                return None;
            };
            if *id != name {
                return None;
            }
            Some(Self {
                name: id,
                title: action
                    .title
                    .trim_start_matches("Search ")
                    .trim_end_matches('…'),
                handler: action.panel?,
            })
        })
    }

    pub async fn open(self, block: &str, thread: &str) -> Result<()> {
        let rex = crate::rex::Rex::find();
        if matches!(self.handler, Handler::Thread(_))
            && rex.reply_picker(block, thread, self.name).await?
        {
            return Ok(());
        }
        rex.layer(
            block,
            self.title,
            if self.name == "copy" {
                [0.04, 0.05, 0.92, 0.90]
            } else {
                [0.08, 0.1, 0.84, 0.8]
            },
            &["panel", self.name, "--thread", thread],
        )
        .await
    }

    pub async fn show(
        self,
        client: &Env,
        state: &ThreadState,
        selection: &Selection,
    ) -> Result<()> {
        match self.handler {
            Handler::Thread(pick) => pick(client, state, selection).await,
            Handler::Dashboard(open) => open().await,
        }
    }
}

pub(crate) async fn run(view: View, target: crate::Target, selection: &Selection) -> Result<()> {
    let _scheme = (!selection.items).then(crate::scheme::listen);
    if let Handler::Dashboard(open) = view.handler {
        anyhow::ensure!(!selection.native(), "Use the live dashboard in a Rex panel");
        return open().await;
    }
    let dismissed = tokio::time::Instant::now() + MAC_PICKER_DISMISSAL;
    let (client, thread) = crate::t3::thread(&target.resolve().await?)?;
    let state = client.thread(&thread.thread, true).await?;
    anyhow::ensure!(
        state.thread_id() == thread.thread,
        "T3 returned a different thread"
    );
    if selection.focus_after_picker {
        let source = target.block.as_deref().context("Missing picker source")?;
        tokio::time::sleep_until(dismissed).await;
        crate::rex::Rex::find().focus_picker_layer(source).await?;
    }
    view.show(&client, &state, selection).await
}

pub struct Screen;

impl Screen {
    pub fn enter() -> Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        out("\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[?2004h");
        Ok(Self)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        out("\x1b[?2004l\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[?1049l");
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

pub async fn choose(
    title: &str,
    summary: &[&str],
    items: Vec<Item>,
    verb: &str,
) -> Result<Option<String>> {
    pick(title, summary, &mut Menu::new(items, None), verb).await
}

pub async fn pick(
    title: &str,
    summary: &[&str],
    menu: &mut Menu,
    verb: &str,
) -> Result<Option<String>> {
    let mut painter = Painter::default();
    let _screen = Screen::enter()?;
    let _keys = crate::scheme::keys();
    let mut input = EventStream::new();
    loop {
        let size = draw(title, summary, menu, verb, &mut painter)?;
        let event = input.next().await.context("Input closed")??;
        match respond(menu, event, size) {
            MenuKey::Chose(id) => return Ok(Some(id)),
            MenuKey::Close => return Ok(None),
            MenuKey::Moved => {}
        }
    }
}

pub fn draw(
    title: &str,
    summary: &[&str],
    menu: &mut Menu,
    verb: &str,
    painter: &mut Painter,
) -> Result<(usize, u16)> {
    menu.hide_filter = true;
    menu.detail_column = menu
        .items
        .iter()
        .filter(|item| !item.detail.is_empty())
        .map(|item| unicode_width::UnicodeWidthStr::width(item.label.as_str()))
        .max()
        .unwrap_or_default()
        .min(28);
    draw_with(title, summary, menu, verb, |menu, top, width, height| {
        menu.lines(painter, top, width, height)
    })
}

pub fn draw_with(
    title: &str,
    summary: &[&str],
    menu: &mut Menu,
    verb: &str,
    render: impl FnOnce(&mut Menu, u16, usize, usize) -> Vec<String>,
) -> Result<(usize, u16)> {
    let (cols, rows) = crossterm::terminal::size()?;
    let width = usize::from(cols.saturating_sub(4));
    let mut frame = String::from("\x1b[?2026h\x1b[H\x1b[2J");
    if rows < 6 || width < 12 {
        frame.push_str(&fit("Enlarge pane · Esc", usize::from(cols)));
    } else {
        let header = fit(&one_line(title), width);
        frame.push_str(&format!("\x1b[1;3H{BLUE}{BOLD}{header}{RESET}"));
        let count = summary.len().min(usize::from(rows - 5));
        for (i, line) in summary.iter().take(count).enumerate() {
            frame.push_str(&format!(
                "\x1b[{};3H{DIM}{}{RESET}",
                i + 2,
                fit(&one_line(line), width)
            ));
        }
        let top = count as u16 + 2;
        if !menu.filter.is_empty() {
            frame.push_str(&format!(
                "\x1b[{top};3H{BLUE}› {RESET}{}",
                fit(&menu.filter, width - 2)
            ));
        }
        for (i, line) in render(menu, top, width, usize::from(rows - top - 1))
            .iter()
            .enumerate()
        {
            frame.push_str(&format!("\x1b[{};3H{line}", usize::from(top) + i + 1));
        }
        let hint = if width < 44 {
            format!("↵ {verb}   Esc Back   ↑↓")
        } else {
            format!("↵ {verb}   Esc Back   ↑↓ Move   Type to filter")
        };
        frame.push_str(&format!("\x1b[{rows};3H{DIM}{}{RESET}", fit(&hint, width)));
    }
    frame.push_str("\x1b[?2026l");
    out(&frame);
    Ok((width, rows))
}

pub fn respond(menu: &mut Menu, event: Event, (width, rows): (usize, u16)) -> MenuKey {
    match event {
        Event::Key(k) if k.kind != KeyEventKind::Release => match k.code {
            KeyCode::Esc => MenuKey::Close,
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => MenuKey::Close,
            _ if rows < 6 || width < 12 => MenuKey::Moved,
            KeyCode::Tab | KeyCode::BackTab => MenuKey::Moved,
            KeyCode::Char(c) if c.is_control() || menu.filter.len() >= 256 => MenuKey::Moved,
            KeyCode::Enter if menu.shown().is_empty() => MenuKey::Moved,
            _ => menu.key(k),
        },
        Event::Mouse(m) if rows >= 6 && width >= 12 => match m.kind {
            MouseEventKind::Down(MouseButton::Left) => match menu.click(m.row) {
                Some(id) => MenuKey::Chose(id),
                None => MenuKey::Moved,
            },
            MouseEventKind::ScrollUp => menu.key(KeyCode::Up.into()),
            MouseEventKind::ScrollDown => menu.key(KeyCode::Down.into()),
            _ => MenuKey::Moved,
        },
        _ => MenuKey::Moved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_picker_keeps_the_filter_clear_of_the_thread_name() {
        let name = "A long thread title\n".repeat(20);
        let prompt = palette_prompt(
            "Thread controls · Idle",
            &[&name, "Atlas"],
            &[Item::new("pin", "Pin thread")],
            "Choose",
            |_, row| row.id.clone(),
        )
        .unwrap();
        let data: serde_json::Value = serde_json::from_str(&prompt).unwrap();
        assert_eq!(data["title"], "Thread controls · Idle");
        let hint = data["placeholder"].as_str().unwrap();
        assert!(hint.starts_with("A long thread title"));
        assert!(!hint.contains('\n'));
        assert!(hint.chars().count() <= 160);
    }

    #[test]
    fn native_picker_falls_back_instead_of_truncating_a_long_thread() {
        let mut row = Item::new("0", "Read");
        row.detail = "src/main.rs".into();
        let prompt = |rows: &[Item]| {
            palette_prompt("Inspect turns", &["T"], rows, "Inspect", |i, _| {
                i.to_string()
            })
        };
        let mut rows = vec![row; crate::rex::PROMPT_ITEMS];
        let data: serde_json::Value = serde_json::from_str(&prompt(&rows).unwrap()).unwrap();
        assert_eq!(data["items"][1999]["subtitle"], "src/main.rs");
        assert_eq!(data["items"][1999]["id"], "1999");
        rows.push(Item::new("2000", "Edit"));
        assert!(prompt(&rows).is_none());
        assert!(prompt(&[]).is_none());
        let large = vec![Item::new("0", "界".repeat(100)); 1800];
        assert!(prompt(&large).is_none());
    }
}
