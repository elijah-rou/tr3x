use anyhow::{Context, Result};
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use futures_util::StreamExt;

use crate::chat::{BLUE, BOLD, DIM, RESET, fit, one_line};
use crate::icons::Painter;
use crate::picker::{Item, Menu, MenuKey};
use crate::term::out;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum View {
    Visual,
    Delegate,
    Agents,
    Inspect,
    Controls,
    Copy,
}

impl View {
    pub async fn open(self, block: &str, thread: &str) -> Result<()> {
        let (title, name) = match self {
            Self::Visual => ("Visual Dashboard", "visual"),
            Self::Delegate => ("Delegate Task", "delegate"),
            Self::Agents => ("Agent Dashboard", "agents"),
            Self::Inspect => ("Inspect Turns", "inspect"),
            Self::Controls => ("Thread Controls", "controls"),
            Self::Copy => ("Copy from Thread", "copy"),
        };
        crate::rex::Rex::find()
            .layer(
                block,
                title,
                [0.08, 0.1, 0.84, 0.8],
                &["panel", name, "--thread", thread],
            )
            .await
    }
}

pub async fn run(view: View, target: crate::Target) -> Result<()> {
    let _scheme = (!matches!(view, View::Visual)).then(crate::scheme::listen);
    let current = async {
        let (client, thread) = crate::t3::thread(&target.resolve().await?)?;
        let state = client.thread(&thread.thread, true).await?;
        anyhow::ensure!(
            state.thread_id() == thread.thread,
            "T3 returned a different thread"
        );
        Ok::<_, anyhow::Error>((client, state))
    };
    match view {
        View::Visual => crate::visual::dashboard().await,
        View::Delegate => {
            let (client, state) = current.await?;
            crate::delegate::choose(&client, &state).await
        }
        View::Agents => crate::agents::choose().await,
        View::Inspect => {
            let (client, state) = current.await?;
            crate::inspect::choose(&client, &state).await
        }
        View::Controls => {
            let (client, state) = current.await?;
            crate::controls::choose(&client, &state).await
        }
        View::Copy => {
            let (client, state) = current.await?;
            crate::copy::choose(&client, &state).await
        }
    }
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
        for (i, line) in menu
            .lines(painter, top, width, usize::from(rows - top - 1))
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
