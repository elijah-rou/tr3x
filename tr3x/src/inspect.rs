use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use futures_util::StreamExt;
use serde_json::{Value, json};
use t3client::env::Env;
use t3client::projection::ThreadState;
use t3client::transcript::{self, BlockKind};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::chat::{BLUE, BOLD, DIM, GREEN, RED, RESET, fit, one_line};
use crate::panel::{self, Screen};
use crate::picker::{Item, Menu, Trailing, split_row};
use crate::term::out;

#[derive(Hash)]
enum Entry<'a> {
    Diff(u64, Option<&'a str>),
    Tool(&'a Value),
}

fn entries(state: &ThreadState, native: bool) -> Vec<(Item, Entry<'_>)> {
    let mut turns = BTreeMap::<u64, Vec<(Item, Entry)>>::new();
    for checkpoint in state.list("checkpoints") {
        if checkpoint["threadId"] != state.thread_id()
            || checkpoint["status"] != "ready"
            || checkpoint["conversationOnly"] == true
        {
            continue;
        }
        let Some(n) = checkpoint["appRunOrdinal"].as_u64().filter(|&n| n > 0) else {
            continue;
        };
        let mut row = Item::new("", "Turn diff");
        row.trailing = Trailing::Value(format!("Checkpoint {} → {n}", n - 1));
        if native {
            row.rex_icon = Some("branch");
        }
        turns
            .entry(n)
            .or_insert_with(|| vec![(row, Entry::Diff(n, checkpoint["id"].as_str()))]);
    }
    for item in state.items() {
        let Some(block) = transcript::describe_plain(item, state.runs_for(item))
            .filter(|b| b.kind == BlockKind::Tool)
        else {
            continue;
        };
        if item["threadId"]
            .as_str()
            .is_some_and(|id| id != state.thread_id())
        {
            continue;
        }
        let n = state
            .run(&block.run_id)
            .and_then(|r| r["ordinal"].as_u64())
            .unwrap_or_default();
        let (kind, icon) = match block.item_type.as_str() {
            "command_execution" => (
                block
                    .exit_code
                    .map_or_else(|| "Command".into(), |c| format!("Exit {c}")),
                "terminal",
            ),
            "file_change" => ("Edit".into(), "code"),
            "web_search" => ("Web search".into(), "globe"),
            "file_search" => ("File search".into(), "document"),
            _ => (one_line(&block.header), "document"),
        };
        let text = fit(&one_line(&block.detail), 160);
        let mut row = if text.is_empty() || text == kind {
            Item::new("", fit(&kind, 26))
        } else if native {
            let (title, rest) = split_row(&text, 48);
            let mut row = Item::new("", title);
            row.detail = fit(&kind, 26);
            if !rest.is_empty() {
                row.detail.push_str(&format!(" · {}", rest.trim_start()));
            }
            row
        } else {
            let mut row = Item::new("", text);
            row.trailing = Trailing::Value(fit(&kind, 26));
            row
        };
        if native {
            row.rex_icon = Some(icon);
            if n > 0 {
                row.trailing = Trailing::Value(format!("Turn {n}"));
            }
        }
        turns.entry(n).or_default().push((row, Entry::Tool(item)));
    }
    let mut rows = Vec::new();
    for (n, items) in turns.into_iter().rev() {
        let section = if n == 0 {
            "Tools".into()
        } else {
            format!("Turn {n}")
        };
        for (mut row, entry) in items {
            row.id = rows.len().to_string();
            if !native {
                row.section = Some(section.clone());
            }
            rows.push((row, entry));
        }
    }
    rows
}

fn patch(result: &Value, thread: &str, n: u64) -> Result<String> {
    ensure!(
        result["threadId"] == thread
            && result["fromTurnCount"] == n - 1
            && result["toTurnCount"] == n,
        "T3 returned a different thread or turn range"
    );
    let mut text = result["diff"]
        .as_str()
        .context("Missing checkpoint diff")?
        .to_owned();
    if let Some(repos) = result.get("repositories") {
        for repo in repos.as_array().context("Invalid repository list")? {
            let name = repo["name"].as_str().context("Missing repository name")?;
            let diff = repo["diff"].as_str().context("Missing repository diff")?;
            if !diff.is_empty() {
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(&format!("Repository · {name}\n{diff}"));
            }
        }
    }
    if text.is_empty() {
        text.push_str("No file changes in this turn.");
    }
    Ok(text)
}

fn tool_text(item: &Value) -> Result<String> {
    let mut sections = Vec::new();
    if let Some(diff) = item["diffStr"].as_str().filter(|s| !s.is_empty()) {
        return Ok(diff.to_owned());
    }
    for (key, label) in [
        ("prompt", "Task"),
        ("progress", "Progress"),
        ("result", "Result"),
        ("input", "Input"),
        ("pattern", "Pattern"),
        ("patterns", "Search"),
        ("results", "Results"),
        ("changes", "Files"),
        ("oldStr", "Before"),
        ("newStr", "After"),
        ("output", "Output"),
        ("failure", "Failure"),
    ] {
        if let Some(value) = item.get(key).filter(|v| !v.is_null()) {
            let body = match value {
                Value::String(s) => s.clone(),
                other => serde_json::to_string_pretty(other)?,
            };
            sections.push(format!("{label}\n{body}"));
        }
    }
    if sections.is_empty() {
        return Ok("No further detail recorded by T3.".into());
    }
    Ok(sections.join("\n\n"))
}

fn omitted(item: &Value) -> bool {
    ["outputOmitted", "resultOmitted", "promptOmitted"]
        .iter()
        .any(|&k| item[k] == true)
}

async fn turn_diff(client: &Env, thread: &str, turn: u64) -> Result<String> {
    ensure!(turn > 0, "A turn number starts at one");
    let args = json!({"threadId":thread,"fromTurnCount":turn-1,"toTurnCount":turn});
    let result = client.call("orchestration.getTurnDiff", args).await?;
    patch(&result, thread, turn)
}

impl Entry<'_> {
    async fn load(&self, client: &Env, thread: &str) -> Result<(String, bool)> {
        match self {
            Entry::Diff(n, _) => Ok((turn_diff(client, thread, *n).await?, true)),
            Entry::Tool(item) if omitted(item) => {
                let id = item["id"].as_str().context("Missing tool ID")?;
                let rev = item["updatedAt"].as_str().unwrap_or_default();
                let full = client.turn_item(thread, id, rev).await?;
                ensure!(
                    full["id"] == id
                        && full["threadId"] == thread
                        && full["type"] == item["type"]
                        && full["runId"] == item["runId"]
                        && !omitted(&full)
                        && (item["outputOmitted"] != true || full.get("output").is_some())
                        && (item["resultOmitted"] != true || full["result"].is_string())
                        && (item["promptOmitted"] != true || full["prompt"].is_string()),
                    "Tool output is unavailable. Reopen the inspector to refresh."
                );
                Ok((tool_text(&full)?, false))
            }
            Entry::Tool(item) => Ok((tool_text(item)?, item["diffStr"].is_string())),
        }
    }
}

fn lines(text: &str, diff: bool, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in transcript::plain(&text.replace('\t', "    ")).lines() {
        let color = if !diff {
            ""
        } else if line.starts_with("@@")
            || line.starts_with("diff --git")
            || line.starts_with("Repository ·")
        {
            BLUE
        } else if line.starts_with('+') {
            GREEN
        } else if line.starts_with('-') {
            RED
        } else {
            ""
        };
        let (mut start, mut used) = (0, 0);
        for (i, cluster) in line.grapheme_indices(true) {
            let size = cluster.width();
            if used + size > width && i > start {
                out.push(format!("{color}{}{RESET}", &line[start..i]));
                start = i;
                used = 0;
            }
            used += size;
        }
        out.push(format!("{color}{}{RESET}", &line[start..]));
    }
    out
}

async fn read(title: &str, text: &str, diff: bool) -> Result<()> {
    let _screen = Screen::enter()?;
    let _keys = crate::scheme::keys();
    let mut input = EventStream::new();
    let (mut width, mut offset, mut body) = (0, 0usize, Vec::new());
    let mut notice = String::new();
    loop {
        let (cols, rows) = crossterm::terminal::size()?;
        let room = usize::from(cols.saturating_sub(4)).max(1);
        let page = usize::from(rows.saturating_sub(4));
        let mut frame = String::from("\x1b[?2026h\x1b[H\x1b[2J");
        if room < 12 || page == 0 {
            frame.push_str(&fit("Enlarge pane · Esc", usize::from(cols)));
        } else {
            if width != room {
                width = room;
                body = lines(text, diff, width);
            }
            offset = offset.min(body.len().saturating_sub(page));
            frame.push_str(&format!(
                "\x1b[1;3H{BLUE}{BOLD}{}{RESET}",
                fit(title, width)
            ));
            for (i, line) in body.iter().skip(offset).take(page).enumerate() {
                frame.push_str(&format!("\x1b[{};3H{line}", i + 3));
            }
            let hint = if !notice.is_empty() {
                notice.as_str()
            } else if width < 54 {
                "Esc Back  C Copy  ↑↓"
            } else {
                "Esc Back   C Copy view   ↑↓ Scroll   PgUp/PgDn"
            };
            let footer = format!(
                "{}   {}–{}/{}",
                hint,
                offset + 1,
                (offset + page).min(body.len()),
                body.len()
            );
            frame.push_str(&format!(
                "\x1b[{rows};3H{DIM}{}{RESET}",
                fit(&footer, width)
            ));
        }
        frame.push_str("\x1b[?2026l");
        out(&frame);
        notice.clear();
        match input.next().await.context("Input closed")?? {
            Event::Key(k) if k.kind != KeyEventKind::Release => match k.code {
                KeyCode::Esc | KeyCode::Char('q') => break,
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break,
                KeyCode::Char('c' | 'C') => {
                    notice = match crate::term::clipboard_sequence(text) {
                        Ok(sequence) => {
                            out(&sequence);
                            "Sent to Rex clipboard".into()
                        }
                        Err(err) => one_line(&err.to_string()),
                    };
                }
                KeyCode::Down => offset = offset.saturating_add(1),
                KeyCode::Up => offset = offset.saturating_sub(1),
                KeyCode::PageDown | KeyCode::Char(' ') => offset = offset.saturating_add(page),
                KeyCode::PageUp => offset = offset.saturating_sub(page),
                KeyCode::Home => offset = 0,
                KeyCode::End => offset = usize::MAX,
                _ => {}
            },
            Event::Mouse(m) => match m.kind {
                MouseEventKind::ScrollUp => offset = offset.saturating_sub(3),
                MouseEventKind::ScrollDown => offset = offset.saturating_add(3),
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let (rows, choices): (Vec<_>, Vec<_>) = entries(state, selection.items).into_iter().unzip();
    if rows.is_empty() && !selection.native() {
        return read(
            "Inspect turns",
            "No tools or ready checkpoints in this thread yet.",
            false,
        )
        .await;
    }
    let mut menu = Menu::new(rows, None);
    let title = state.thread()["title"].as_str().unwrap_or_default();
    while let Some(index) = selection
        .select("Inspect turns", &[title], &mut menu, "Inspect", |i| {
            (client.id(), state.thread_id(), &choices[i])
        })
        .await?
    {
        let row = &menu.items[index];
        let heading = format!(
            "{} · {}   {}",
            row.section.as_deref().unwrap_or_default(),
            row.label,
            row.trailing.text()
        );
        match choices[index].load(client, state.thread_id()).await {
            Ok((text, diff)) => read(&heading, &text, diff).await?,
            Err(err) => read(&heading, &format!("Unavailable\n\n{err:#}"), false).await?,
        }
        if selection.native() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_app_turn_once_across_scopes_and_only_shows_own_tools() {
        let state = ThreadState::from_snapshot(&json!({"projection":{
            "thread":{"id":"t"},
            "checkpoints":[
                {"threadId":"t","appRunOrdinal":2,"ordinalWithinScope":7,"status":"ready"},
                {"threadId":"t","appRunOrdinal":2,"ordinalWithinScope":1,"status":"ready"},
                {"threadId":"t","appRunOrdinal":3,"status":"ready","conversationOnly":true},
                {"threadId":"t","appRunOrdinal":null,"status":"ready"},
                {"threadId":"other","appRunOrdinal":5,"status":"ready"},
                {"threadId":"t","appRunOrdinal":1,"status":"stale"}
            ],
            "runs":[{"id":"a","ordinal":1},{"id":"b","ordinal":2}],
            "turnItems":[
                {"type":"command_execution","runId":"a","input":"echo test","exitCode":0},
                {"type":"dynamic_tool","runId":"b","title":"Read\u{1b}[H","input":{"path":"a.rs"}},
                {"type":"reasoning","runId":"b","text":"private"},
                {"type":"web_search","threadId":"parent","runId":"c"}
            ]
        }}))
        .unwrap();
        let rows = entries(&state, false);
        assert_eq!(rows.len(), 3);
        assert!(matches!(rows[0].1, Entry::Diff(2, _)));
        assert_eq!(rows[1].0.section.as_deref(), Some("Turn 2"));
        assert!(!rows[1].0.label.contains('\x1b'));
        assert_eq!(rows[2].0.label, "echo test");
        assert_eq!(rows[2].0.trailing.text(), "Exit 0");
        let native = entries(&state, true);
        assert_eq!(native[0].0.trailing.text(), "Checkpoint 1 → 2");
        assert!(native[0].0.detail.is_empty());
        assert_eq!(native[1].0.trailing.text(), "Turn 2");
        assert_eq!(native[2].0.trailing.text(), "Turn 1");
        assert_eq!(native[2].0.label, "echo test");
        assert_eq!(native[2].0.detail, "Exit 0");
    }

    #[test]
    fn long_commands_keep_the_exit_code_and_continue_in_the_native_subtitle() {
        let command = "cargo test --locked --workspace --all-features --no-fail-fast";
        let state = ThreadState::from_snapshot(&json!({"projection":{
            "thread":{"id":"t"},
            "runs":[{"id":"r","ordinal":4}],
            "turnItems":[{"type":"command_execution","runId":"r","input":command,"exitCode":1}]
        }}))
        .unwrap();
        let native = entries(&state, true);
        let row = &native[0].0;
        assert_eq!(row.label, "cargo test --locked --workspace --all-features");
        assert_eq!(row.detail, "Exit 1 · --no-fail-fast");
        assert_eq!(row.trailing.text(), "Turn 4");
        let terminal = entries(&state, false);
        let tool = &terminal[0].0;
        assert_eq!(tool.id, row.id);
        assert_eq!(tool.label, command);
        let mut menu = Menu::new(vec![tool.clone()], None);
        let lines = menu.lines(&mut crate::icons::Painter::default(), 0, 34, 2);
        assert!(lines[1].contains("cargo test") && lines[1].contains("Exit 1"));
    }

    #[test]
    fn rejects_wrong_turn_and_keeps_other_repositories_when_root_is_empty() {
        let diff = json!({"threadId":"t","fromTurnCount":0,"toTurnCount":1,"diff":"",
            "repositories":[{"name":"sdk","diff":"+first\n"},{"name":"app","diff":"-other"}]});
        assert!(patch(&diff, "t", 2).is_err());
        assert!(patch(&diff, "x", 1).is_err());
        assert_eq!(
            patch(&diff, "t", 1).unwrap(),
            "Repository · sdk\n+first\n\n\nRepository · app\n-other"
        );
    }

    #[test]
    fn inspector_keeps_long_output_and_wraps_without_passing_terminal_sequences() {
        let output = format!("{}END\u{1b}]52;c;X\u{7}", "界,\n".repeat(2000));
        let body =
            tool_text(&json!({"type":"command_execution","input":"cat","output":output})).unwrap();
        assert_eq!(body, format!("Input\ncat\n\nOutput\n{output}"));
        let wrapped = lines(&body, false, 8);
        assert!(wrapped.iter().any(|l| l.contains("END")));
        assert!(
            wrapped
                .iter()
                .all(|l| !l.contains("\x1b]") && !l.contains('\x07'))
        );
        assert_eq!(lines("+界界界界", true, 5).len(), 2);
        assert!(omitted(&json!({"promptOmitted":true})));
    }
}
