use anyhow::{Context, Result, ensure};
use serde_json::Value;
use t3client::env::Env;
use t3client::inbox::{self, Capabilities};
use t3client::projection::{ShellState, ThreadState};

use crate::chat::{fit, one_line};
use crate::picker::{Item, Menu, Settings, Trailing};
use crate::prompt::{self, Answer};
use crate::rex::Rex;
use crate::t3::{self, Lifecycle};
use crate::{panel, status};

fn actions(thread: &Value, busy: bool, caps: Capabilities, model: &str) -> Vec<Item> {
    use Trailing::{Empty, Shortcut};
    let mut rows = Vec::new();
    let mut add = |id: &str, label: &str, icon, trailing| {
        let mut row = Item::new(id, label);
        row.rex_icon = Some(icon);
        row.trailing = trailing;
        rows.push(row);
    };
    add("settings", "Settings…", "gear", Shortcut("Ctrl+,"));
    add(
        "inspect",
        "Inspect turns…",
        "code",
        Shortcut("Ctrl+Shift+I"),
    );
    add("copy", "Copy…", "document", Shortcut("Ctrl+Shift+C"));
    add("find", "Find thread…", "folder", Empty);
    if caps.settlement {
        if thread["settledOverride"] == "settled" {
            add("unsettle", "Reopen thread", "tag", Empty);
        } else if !busy {
            add("settle", "Settle thread", "tag", Empty);
        }
    }
    if caps.snooze {
        if inbox::effective_snoozed(thread, t3::now_ms()) {
            add("wake", "Wake thread", "tag", Empty);
        } else {
            add("snooze", "Snooze thread…", "clock", Empty);
        }
    }
    if thread["pinnedAt"].is_null() {
        add("pin", "Pin thread", "tag", Empty);
    } else {
        add("unpin", "Unpin thread", "tag", Empty);
    }
    add("rename", "Rename…", "tag", Empty);
    add("fork", "Fork thread", "branch", Empty);
    let model = one_line(model);
    let current = if model.is_empty() {
        Empty
    } else {
        Trailing::Value(fit(&model, 24))
    };
    add("model", "Model, effort and access…", "star", current);
    add("open", "Open in T3 Code", "link", Empty);
    add("link", "Copy thread link", "link", Empty);
    if let Some(pr) = status::pull_request(thread) {
        let state = match pr.state.as_deref() {
            Some("open") if pr.draft => "Draft",
            Some("open") => "Open",
            Some("merged") => "Merged",
            Some("closed") => "Closed",
            _ => "",
        };
        let mut label = format!("#{}", pr.number);
        if !state.is_empty() {
            label.push_str(&format!(" · {state}"));
        }
        add("pr", "Show pull request", "branch", Trailing::Value(label));
    }
    if busy {
        add("stop", "Stop thread…", "tag", Empty);
    } else {
        add("archive", "Archive…", "tag", Empty);
    }
    rows
}

fn details(
    state: &ThreadState,
    shell: &ShellState,
    thread: &Value,
    config: &Value,
    settings: &Settings,
) -> Vec<String> {
    let project = inbox::project_title(
        Some(shell),
        thread["projectId"].as_str().unwrap_or_default(),
    );
    let mut location = project.to_string();
    if let Some(branch) = thread["branch"].as_str() {
        location.push_str(&format!(" · {branch}"));
    }
    let mut info = settings
        .effort_label(config)
        .into_iter()
        .chain([settings.mode_label()])
        .collect::<Vec<_>>();
    if let Some(ctx) = status::context(&state.projection) {
        let text = ctx
            .left()
            .map(|n| format!("{n}% context left"))
            .unwrap_or_else(|| format!("{} tokens used", status::tokens(ctx.used)));
        info.push(text);
    }
    let mut lines = vec![
        one_line(thread["title"].as_str().unwrap_or("Untitled")),
        location,
        info.join(" · "),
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

fn commands(rows: Vec<Item>) -> Menu {
    let mut menu = Menu::new(rows, None);
    menu.search_prefix = "T3";
    menu.fuzzy = true;
    menu
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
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
    let live = Settings::of_thread(&config, state.thread());
    let settings = crate::settings::for_reply(&key, &config, &live);
    let rows = actions(
        thread,
        busy,
        t3::capabilities(client),
        &settings.model_label(&config),
    );
    let block = || std::env::var("REX_BLOCK").context("Open this thread in Rex first");
    let status =
        inbox::status_label(thread, t3::now_ms()).unwrap_or(if busy { "Active" } else { "Idle" });
    let lines = details(state, &shell, thread, &config, &settings);
    let summary: Vec<_> = std::iter::once(status)
        .chain(lines.iter().map(String::as_str))
        .collect();
    let mut menu = commands(rows);
    let Some(at) = selection
        .select("T3 Commands", &summary, &mut menu, "Open", |_| (&key, run))
        .await?
    else {
        return Ok(());
    };
    let choice = menu.items.swap_remove(at).id;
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
                    "The running turn changed. Open T3 Commands again."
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
            actions(t, busy, caps, "Fast")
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
    fn pull_request_status_is_shown_only_for_linked_requests() {
        let status = |thread: &Value| {
            actions(thread, false, Capabilities::default(), "")
                .into_iter()
                .find(|row| row.id == "pr")
                .map(|row| row.trailing.text().to_owned())
        };
        assert_eq!(status(&json!({})), None);
        let mut thread = json!({"pullRequests": [
            {"number": 7, "url": "https://example.invalid/pull/7", "linkedAt": "2026-12-17"}
        ]});
        assert_eq!(status(&thread).as_deref(), Some("#7"));
        thread["pullRequests"].as_array_mut().unwrap().push(json!({
            "number": 6, "url": "https://example.invalid/pull/6", "linkedAt": "2026-12-16",
            "snapshot": {"state": "open"}
        }));
        assert_eq!(status(&thread).as_deref(), Some("#6 · Open"));
        for (state, draft, label) in [
            ("open", false, "#42 · Open"),
            ("open", true, "#42 · Draft"),
            ("merged", false, "#42 · Merged"),
            ("closed", true, "#42 · Closed"),
            ("other", false, "#42"),
        ] {
            let thread = json!({"pullRequests": [{
                "number": 42, "url": "https://example.invalid/pull/42",
                "snapshot": {"state": state, "isDraft": draft}
            }]});
            assert_eq!(status(&thread).as_deref(), Some(label));
        }
    }

    #[test]
    fn command_search_respects_activity_without_nested_controls() {
        let caps = Capabilities {
            settlement: true,
            snooze: true,
        };
        let mut menu = commands(actions(&json!({}), true, caps, "Fast"));
        assert!(menu.items.iter().all(|item| !item.label.starts_with("T3 ")));
        for (query, id) in [
            ("settings", "settings"),
            ("inspect", "inspect"),
            ("t3 settings", "settings"),
            ("T3 Inspect", "inspect"),
            ("t3 stop", "stop"),
            ("rename", "rename"),
        ] {
            menu.filter = query.into();
            let hits = menu.shown();
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!(menu.items[hits[0]].id, id);
        }
        for query in [
            "settle",
            "archive",
            "agents",
            "dashboard",
            "controls",
            "visual",
            "delegate",
            "approve",
            "delete",
            "rex",
            "shift",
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
