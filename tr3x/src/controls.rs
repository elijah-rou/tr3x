use anyhow::{Context, Result, ensure};
use serde_json::Value;
use t3client::env::Env;
use t3client::inbox::{self, Capabilities};
use t3client::projection::{ShellState, ThreadState};

use crate::chat::one_line;
use crate::picker::{Item, Menu, Settings};
use crate::prompt::{self, Answer};
use crate::rex::Rex;
use crate::t3::{self, Lifecycle};
use crate::{panel, status};

fn actions(thread: &Value, busy: bool, caps: Capabilities) -> Vec<Item> {
    let mut rows = Vec::new();
    let mut add = |section: &str, id: &str, label: &str, detail: &str| {
        let mut row = Item::new(id, label);
        row.section = Some(section.into());
        row.detail = one_line(detail);
        rows.push(row);
    };
    add(
        "Thread",
        "copy",
        "Copy…",
        "Code, messages, commands or link",
    );
    add(
        "Thread",
        "inspect",
        "Inspect turns…",
        "Tool output and changes",
    );
    if caps.settlement {
        if thread["settledOverride"] == "settled" {
            add("Thread", "unsettle", "Reopen thread", "Move to inbox");
        } else if !busy {
            add(
                "Thread",
                "settle",
                "Settle thread",
                "Reopen from Find Thread",
            );
        }
    }
    if caps.snooze {
        if inbox::effective_snoozed(thread, t3::now_ms()) {
            add("Thread", "wake", "Wake thread", "");
        } else {
            add("Thread", "snooze", "Snooze…", "Return later");
        }
    }
    if thread["pinnedAt"].is_null() {
        add("Thread", "pin", "Pin thread", "");
    } else {
        add("Thread", "unpin", "Unpin thread", "");
    }
    add("Thread", "rename", "Rename…", "");
    add("Thread", "fork", "Fork thread", "Continue in a new tab");
    add(
        "Workspace",
        "model",
        "Change model…",
        "Model, effort and access",
    );
    add(
        "Workspace",
        "settings",
        "Settings…",
        "Thread, T3 Code, TR3X and connections",
    );
    add(
        "Workspace",
        "agents",
        "Agent dashboard…",
        "By status and project",
    );
    add("Workspace", "open", "Open in T3 Code", "");
    add("Workspace", "link", "Copy thread link", "");
    if let Some(pr) = status::pull_request(thread) {
        add(
            "Workspace",
            "pr",
            "Show pull request",
            &format!("#{} · {}", pr.number, pr.state),
        );
    }
    if busy {
        add("Running", "stop", "Stop thread…", "Stop before settling");
    } else {
        add("Organize", "archive", "Archive…", "Hide in T3 Code and Rex");
    }
    rows
}

fn details(state: &ThreadState, shell: &ShellState, thread: &Value, config: &Value) -> Vec<String> {
    let project = inbox::project_title(
        Some(shell),
        thread["projectId"].as_str().unwrap_or_default(),
    );
    let mut location = project.to_string();
    if let Some(branch) = thread["branch"].as_str() {
        location.push_str(&format!(" · {branch}"));
    }
    let mut model = Settings::of_thread(config, state.thread()).summary(config, 64);
    if let Some(ctx) = status::context(&state.projection) {
        let text = ctx
            .left()
            .map(|n| format!("{n}% context left"))
            .unwrap_or_else(|| format!("{} tokens used", status::tokens(ctx.used)));
        model.push_str(&format!(" · {text}"));
    }
    let mut lines = vec![
        one_line(thread["title"].as_str().unwrap_or("Untitled")),
        location,
        model,
    ];
    let children: Vec<_> = shell
        .threads
        .iter()
        .filter(|t| {
            t["lineage"]["relationshipToParent"] == "subagent"
                && t["lineage"]["parentThreadId"] == state.thread_id()
        })
        .filter_map(|t| {
            let status = inbox::status_label(t, t3::now_ms())?;
            Some(format!(
                "{} · {status}",
                t["title"].as_str().unwrap_or("Subagent")
            ))
        })
        .collect();
    if !children.is_empty() {
        lines.push(format!("↳ {}", children.join("   ·   ")));
    }
    lines
}

async fn confirm(title: &str, label: &str) -> Result<bool> {
    let rows = vec![Item::new("cancel", "Cancel"), Item::new("confirm", label)];
    Ok(panel::choose(label, &[title], rows, "Choose")
        .await?
        .as_deref()
        == Some("confirm"))
}

async fn snooze() -> Result<Option<Lifecycle>> {
    let rows = [
        ("1h", "1 hour"),
        ("3h", "3 hours"),
        ("tomorrow", "Tomorrow at 9 am"),
        ("7d", "1 week"),
    ]
    .map(|(id, label)| Item::new(id, label));
    let Some(when) = panel::choose("Snooze thread", &[], rows.into(), "Snooze").await? else {
        return Ok(None);
    };
    Ok(Some(Lifecycle::Snooze(
        t3::snooze_ms(&when).context("Unknown snooze time")?,
    )))
}

fn commands(mut rows: Vec<Item>) -> Vec<Item> {
    rows.push(Item::new("controls", "Thread controls…"));
    rows.push(Item::new("find", "Find thread…"));
    rows.sort_by_key(|row| match row.id.as_str() {
        "settings" => 0,
        "inspect" => 1,
        "copy" => 2,
        "agents" => 3,
        "controls" => 4,
        "find" => 5,
        _ => 6,
    });
    for row in &mut rows {
        let (name, icon, shortcut) = match row.id.as_str() {
            "settings" => ("Settings…", "gear", Some("Ctrl+,")),
            "agents" => ("Agents dashboard…", "folder", Some("Ctrl+.")),
            "inspect" => ("Inspect turns…", "code", Some("Ctrl+Shift+I")),
            "copy" => ("Copy…", "document", Some("Ctrl+Shift+C")),
            "find" => ("Find thread…", "folder", None),
            "model" => ("Model, effort and access…", "star", None),
            "snooze" => ("Snooze thread…", "clock", None),
            "controls" => ("Thread controls…", "terminal", Some("Ctrl+D")),
            "open" | "link" => (row.label.as_str(), "link", None),
            "pr" | "fork" => (row.label.as_str(), "branch", None),
            _ => (row.label.as_str(), "tag", None),
        };
        row.label = format!("T3 {name}");
        row.detail.clear();
        row.section = None;
        row.rex_icon = Some(icon);
        row.shortcut = shortcut;
    }
    rows
}

pub async fn choose(
    client: &Env,
    state: &ThreadState,
    selection: &panel::Selection,
    search: bool,
) -> Result<()> {
    let (shell, config) = tokio::try_join!(client.shell(), client.server_config())?;
    let id = state.thread_id();
    let thread = inbox::find_thread(&shell, id).unwrap_or_else(|| state.thread());
    let key = format!("{}/{id}", client.id());
    let title = one_line(thread["title"].as_str().unwrap_or_default());
    let run = thread["activeRunId"]
        .as_str()
        .or_else(|| state.active_run()?["id"].as_str());
    let busy = run.is_some()
        || inbox::pending_kind(thread).is_some()
        || !state.pending_requests().is_empty();
    let rows = actions(thread, busy, t3::capabilities(client));
    let block = || std::env::var("REX_BLOCK").context("Open this thread in Rex first");
    let mut choice = None;
    if search {
        let mut menu = Menu::new(commands(rows.clone()), None);
        menu.fuzzy = true;
        let Some(at) = selection
            .select(
                "T3 Commands",
                &["Search T3 commands"],
                &mut menu,
                "Open",
                |_| (&key, run),
            )
            .await?
        else {
            return Ok(());
        };
        if menu.items[at].id != "controls" {
            choice = Some(menu.items[at].id.clone());
        }
    }
    let choice = if let Some(id) = choice {
        id
    } else {
        let status = inbox::status_label(thread, t3::now_ms()).unwrap_or(if busy {
            "Active"
        } else {
            "Idle"
        });
        let heading = format!("Thread controls · {status}");
        let lines = details(state, &shell, thread, &config);
        let summary: Vec<_> = lines.iter().map(String::as_str).collect();
        let mut menu = Menu::new(rows, None);
        let local = panel::Selection::default();
        let controls = if search { &local } else { selection };
        let Some(at) = controls
            .select(&heading, &summary, &mut menu, "Choose", |_| (&key, run))
            .await?
        else {
            return Ok(());
        };
        menu.items.swap_remove(at).id
    };
    let action = match choice.as_str() {
        "find" => {
            let (client, _) = Rex::find()
                .owner(&block()?)
                .await?
                .context("Focus this pane to find a thread")?;
            return crate::find::run(Some(client)).await;
        }
        "settle" => Lifecycle::Settle,
        "unsettle" => Lifecycle::Unsettle,
        "wake" => Lifecycle::Wake,
        "snooze" => match snooze().await? {
            Some(action) => action,
            None => return Ok(()),
        },
        "pin" => Lifecycle::Pin,
        "unpin" => Lifecycle::Unpin,
        "rename" => {
            if let Answer::Text(new) = prompt::read("Rename thread", &title, false).await?
                && new != title
            {
                t3::rename(client, id, Some(&new)).await?;
            }
            return Ok(());
        }
        "fork" => {
            let owner = Rex::find()
                .owner(&block()?)
                .await?
                .context("Focus this pane to fork")?;
            let new = t3::fork(client, id, None).await?;
            return crate::find::go_to(&format!("{}/{new}", client.id()), Some(&owner.0)).await;
        }
        "stop" => {
            if confirm(&title, "Stop thread and its running tasks").await? {
                let current = client.shell().await?;
                let fresh = inbox::find_thread(&current, id).context("Thread no longer open")?;
                ensure!(
                    fresh["activeRunId"].as_str() == run,
                    "The running turn changed. Open controls again."
                );
                t3::stop(client, id, run).await?;
            }
            return Ok(());
        }
        "archive" => {
            if !confirm(&title, "Archive thread").await? {
                return Ok(());
            }
            Lifecycle::Archive
        }
        "model" => {
            return Rex::find()
                .layer(&block()?, "Model", [0.2, 0.12, 0.6, 0.76], &["pick", &key])
                .await;
        }
        "pr" => return crate::pr::open(&key, &block()?, false).await,
        "settings" => {
            return crate::settings::choose(client, state, &panel::Selection::default()).await;
        }
        "agents" => return crate::agents::choose().await,
        "inspect" => {
            return crate::inspect::choose(client, state, &panel::Selection::default()).await;
        }
        "copy" => return crate::copy::choose(client, state, &panel::Selection::default()).await,
        "open" | "link" => {
            let url = crate::link::thread(Some(&config), client.id(), id);
            return if choice == "link" {
                crate::copy::send(&url).await
            } else {
                Rex::find().open_url(None, &url).await
            };
        }
        _ => unreachable!("unknown control"),
    };
    client.dispatch(t3::command(id, &action)).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn active_threads_keep_stop_separate_from_settling() {
        let caps = Capabilities {
            settlement: true,
            snooze: true,
        };
        let ids = |t: &Value, busy, caps| {
            actions(t, busy, caps)
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let idle = ids(&json!({}), false, caps);
        assert!(idle.contains("settle") && idle.contains("pin") && idle.contains("archive"));
        assert!(!idle.contains("stop"));
        let working = ids(&json!({}), true, caps);
        assert!(
            working.contains("stop") && !working.contains("settle") && !working.contains("archive")
        );
        let old = ids(&json!({}), false, Capabilities::default());
        assert!(!old.contains("settle") && !old.contains("snooze"));
        let pinned = ids(
            &json!({"pinnedAt":"now","settledOverride":"settled"}),
            false,
            caps,
        );
        assert!(pinned.contains("unsettle") && pinned.contains("unpin"));
    }

    #[test]
    fn command_search_respects_activity_and_exposes_one_dashboard() {
        let caps = Capabilities {
            settlement: true,
            snooze: true,
        };
        let mut menu = Menu::new(commands(actions(&json!({}), true, caps)), None);
        menu.fuzzy = true;
        for (query, id) in [
            ("t3 settings", "settings"),
            ("T3 Inspect", "inspect"),
            ("agents", "agents"),
            ("t3 dashboard", "agents"),
            ("t3 stop", "stop"),
            ("t3 ctrls", "controls"),
        ] {
            menu.filter = query.into();
            let hits = menu.shown();
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!(menu.items[hits[0]].id, id);
        }
        for query in [
            "settle", "archive", "visual", "delegate", "approve", "delete", "rex", "shift",
        ] {
            menu.filter = query.into();
            assert!(menu.shown().is_empty(), "{query}");
        }
    }

    #[test]
    fn control_names_with_arguments_are_still_messages() {
        assert!(crate::actions::handles("controls"));
        assert!(!crate::actions::handles("controls for the search view"));
    }
}
