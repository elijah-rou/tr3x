use anyhow::{Context, Result, ensure};
use serde_json::Value;
use t3client::env::Env;
use t3client::inbox::{self, Capabilities};
use t3client::projection::{ShellState, ThreadState};

use crate::chat::{fit, one_line};
use crate::picker::{Item, Settings, Trailing};
use crate::prompt::{self, Answer};
use crate::rex::Rex;
use crate::t3::{self, Lifecycle};
use crate::{panel, status};

pub(crate) fn actions(thread: &Value, busy: bool, caps: Capabilities, model: &str) -> Vec<Item> {
    use Trailing::{Empty, Shortcut};
    let mut rows = Vec::new();
    let mut add = |id: &str, label: &str, detail: &str, trailing| {
        let mut row = Item::new(id, label);
        row.detail = detail.into();
        row.trailing = trailing;
        rows.push(row);
    };
    if panel::View::find("copy").is_some() {
        add("copy", "Copy…", "", Shortcut("Ctrl+Shift+C"));
    }
    if panel::View::find("inspect").is_some() {
        add("inspect", "Inspect turns…", "", Shortcut("Ctrl+Shift+I"));
    }
    if caps.settlement {
        if thread["settledOverride"] == "settled" {
            add("unsettle", "Reopen thread", "Move to inbox", Empty);
        } else if !busy {
            add("settle", "Settle thread", "Reopen via Find", Empty);
        }
    }
    if caps.snooze {
        if inbox::effective_snoozed(thread, t3::now_ms()) {
            add("wake", "Wake thread", "", Empty);
        } else {
            add("snooze", "Snooze…", "", Empty);
        }
    }
    if thread["pinnedAt"].is_null() {
        add("pin", "Pin thread", "", Empty);
    } else {
        add("unpin", "Unpin thread", "", Empty);
    }
    add("rename", "Rename…", "", Empty);
    add("fork", "Fork thread", "Opens a new tab", Empty);
    let model = one_line(model);
    let current = if model.is_empty() {
        Empty
    } else {
        Trailing::Value(fit(&model, 24))
    };
    add("model", "Change model…", "", current);
    if panel::View::find("settings").is_some() {
        add("settings", "Settings…", "", Shortcut("Ctrl+,"));
    }
    if panel::View::find("agents").is_some() {
        add("agents", "Agent dashboard…", "", Shortcut("Ctrl+."));
    }
    add("open", "Open in T3 Code", "", Empty);
    add("link", "Copy thread link", "", Empty);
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
        add("pr", "Show pull request", "", Trailing::Value(label));
    }
    if busy {
        add("stop", "Stop thread…", "All active tasks", Empty);
    } else {
        add("archive", "Archive…", "Hide in T3 & Rex", Empty);
    }
    rows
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

pub struct ThreadActions<'a> {
    client: &'a Env,
    pub state: &'a ThreadState,
    pub shell: ShellState,
    pub config: Value,
    pub settings: Settings,
    pub key: String,
}

impl<'a> ThreadActions<'a> {
    pub async fn load(client: &'a Env, state: &'a ThreadState) -> Result<Self> {
        let (shell, config) = tokio::try_join!(client.shell(), client.server_config())?;
        let key = format!("{}/{}", client.id(), state.thread_id());
        let live = Settings::of_thread(&config, state.thread());
        let settings = crate::draft::for_reply(&key, &config, &live);
        Ok(Self {
            client,
            state,
            shell,
            config,
            settings,
            key,
        })
    }

    pub fn thread(&self) -> &Value {
        inbox::find_thread(&self.shell, self.state.thread_id())
            .unwrap_or_else(|| self.state.thread())
    }

    pub fn run(&self) -> Option<&str> {
        self.thread()["activeRunId"]
            .as_str()
            .or_else(|| self.state.active_run()?["id"].as_str())
    }

    pub fn busy(&self) -> bool {
        self.run().is_some()
            || inbox::pending_kind(self.thread()).is_some()
            || !self.state.pending_requests().is_empty()
    }

    pub fn rows(&self) -> Vec<Item> {
        actions(
            self.thread(),
            self.busy(),
            t3::capabilities(self.client),
            &self.settings.model_label(&self.config),
        )
    }

    pub async fn apply(&self, choice: &str) -> Result<()> {
        let (client, state, key) = (self.client, self.state, self.key.as_str());
        let id = state.thread_id();
        let title = one_line(self.thread()["title"].as_str().unwrap_or_default());
        let run = self.run();
        let block = || std::env::var("REX_BLOCK").context("Open this thread in Rex first");
        let action = match choice {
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
                    let fresh =
                        inbox::find_thread(&current, id).context("Thread no longer open")?;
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
                    .layer(&block()?, "Model", [0.2, 0.12, 0.6, 0.76], &["pick", key])
                    .await;
            }
            "pr" => return crate::pr::open(key, &block()?, false).await,
            name if let Some(view) = panel::View::find(name) => {
                return view.show(client, state, &panel::Selection::default()).await;
            }
            "open" | "link" => {
                let url = crate::link::thread(Some(&self.config), client.id(), id);
                return if choice == "link" {
                    crate::term::copy(&url).await
                } else {
                    Rex::find().open_url(&url).await
                };
            }
            _ => unreachable!("unknown control"),
        };
        client.dispatch(t3::command(id, &action)).await.map(drop)
    }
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
    fn links_to_the_available_pickers() {
        let rows = actions(&json!({}), false, Capabilities::default(), "");
        for name in ["copy", "inspect", "agents", "settings"] {
            assert_eq!(
                rows.iter().any(|row| row.id == name),
                panel::View::find(name).is_some(),
                "{name}"
            );
        }
    }
}
