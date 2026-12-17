use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crossterm::event::EventStream;
use futures_util::StreamExt;
use serde_json::{Value, json};
use t3client::env::{Env, WatchEvent};
use t3client::hub::{Hub, ThreadRef};
use t3client::inbox;
use t3client::projection::ShellState;
use tokio::sync::mpsc;

use crate::chat::one_line;
use crate::icons::Painter;
use crate::panel::{self, Screen};
use crate::picker::{Item, Menu, MenuKey};
use crate::rex::Rex;
use crate::{sync, t3};

struct Agent {
    key: ThreadRef,
    machine: String,
    title: String,
    project: String,
    branch: Option<String>,
    provider: String,
    model: String,
    parent: Option<(String, String)>,
    tab: bool,
    status: &'static str,
    updated: i64,
}

fn rank(status: &str) -> usize {
    match status {
        "Approval" => 0,
        "Input" => 1,
        "Failed" => 2,
        "Limited" => 3,
        "Working" => 4,
        "Goal" => 5,
        "Waiting" => 6,
        "Done" => 7,
        _ => 8,
    }
}

fn title(thread: &Value) -> String {
    one_line(thread["title"].as_str().unwrap_or("Untitled"))
}

fn on_machine(env: &str, machine: &str, shell: &ShellState, now: i64) -> Vec<Agent> {
    let mut agents = Vec::new();
    for t in &shell.threads {
        let Some(id) = t["id"]
            .as_str()
            .filter(|id| !id.is_empty() && !id.contains('/') && !id.contains(char::is_control))
        else {
            continue;
        };
        let child = t["lineage"]["relationshipToParent"] == "subagent";
        let status =
            inbox::status_label(t, now).unwrap_or(if inbox::finished(t) { "Done" } else { "Idle" });
        let parent_id = t["lineage"]["parentThreadId"].as_str().unwrap_or_default();
        let owner = child
            .then(|| inbox::find_thread(shell, parent_id))
            .flatten();
        let result = child
            && matches!(status, "Done" | "Failed" | "Limited")
            && owner.is_some_and(|p| {
                p["archivedAt"].is_null()
                    && p["settledOverride"] != "settled"
                    && !inbox::effective_snoozed(p, now)
            });
        let settled = t["settledOverride"] == "settled" && !result;
        if !t["archivedAt"].is_null()
            || (!matches!(status, "Approval" | "Input")
                && (settled || inbox::effective_snoozed(t, now)))
        {
            continue;
        }
        let parent = child.then(|| {
            let label = owner
                .map(title)
                .unwrap_or_else(|| "Parent unavailable".into());
            (parent_id.to_owned(), label)
        });
        let project =
            inbox::project_title(Some(shell), t["projectId"].as_str().unwrap_or_default());
        let model = &t["modelSelection"];
        agents.push(Agent {
            key: ThreadRef::new(env, id),
            machine: one_line(machine),
            title: title(t),
            project: one_line(project),
            branch: t["branch"].as_str().map(one_line),
            model: one_line(model["model"].as_str().unwrap_or_default()),
            provider: one_line(model["instanceId"].as_str().unwrap_or_default()),
            parent,
            tab: !child || sync::shown_subagent(t, now),
            status,
            updated: inbox::active_ms(t),
        });
    }
    agents
}

impl Agent {
    fn row(&self) -> Item {
        let label = match self.parent {
            Some(_) => format!("↳ {}", self.title),
            None => self.title.clone(),
        };
        let mut row = Item::new(self.key.to_string(), label);
        row.section = Some(
            match self.status {
                "Approval" => "Needs approval",
                "Input" => "Needs input",
                "Done" => "Completed",
                other => other,
            }
            .into(),
        );
        let mut parts = vec![self.machine.as_str(), &self.project];
        if let Some((_, parent)) = &self.parent {
            parts.push(parent);
        }
        parts.extend(
            [self.provider.as_str(), &self.model]
                .into_iter()
                .filter(|s| !s.is_empty()),
        );
        row.detail = parts.join(" · ");
        row
    }
}

#[derive(Default)]
pub struct Board {
    shells: HashMap<String, ShellState>,
    offline: HashMap<String, String>,
}

impl Board {
    pub fn apply(&mut self, id: String, event: WatchEvent) {
        match event {
            WatchEvent::Item(item) => {
                self.offline.remove(&id);
                self.shells.entry(id).or_default().apply(&item);
            }
            WatchEvent::Reconnecting { .. } => {
                self.offline.insert(id, "reconnecting".into());
            }
            WatchEvent::Failed(reason) => {
                self.offline.insert(id, one_line(&reason));
            }
        }
    }

    pub fn snapshot(&self, hub: &Hub) -> Value {
        let (agents, _) = self.list(hub);
        let rows: Vec<_> = agents
            .into_iter()
            .map(|a| {
                json!({
                    "id": a.key.to_string(), "env": a.key.env, "machine": a.machine,
                    "title": a.title, "project": a.project, "branch": a.branch,
                    "provider": a.provider, "model": a.model, "status": a.status,
                    "parent": a.parent.map(|(_, name)| name), "updated": a.updated
                })
            })
            .collect();
        let machines: Vec<_> = hub
            .envs()
            .iter()
            .map(|env| {
                let status = if self.offline.contains_key(env.id()) {
                    "offline"
                } else if self.shells.contains_key(env.id()) {
                    "live"
                } else {
                    "connecting"
                };
                json!({"id": env.id(), "name": one_line(env.name()), "status": status})
            })
            .collect();
        json!({"agents": rows, "machines": machines})
    }

    fn list(&self, hub: &Hub) -> (Vec<Agent>, String) {
        let mut agents = Vec::new();
        let mut missing = Vec::new();
        let now = t3::now_ms();
        for env in hub.envs() {
            let name = env.name();
            if let Some(error) = self.offline.get(env.id()) {
                missing.push(format!("{name} · {error}"));
            } else if let Some(shell) = self.shells.get(env.id()) {
                agents.extend(on_machine(env.id(), name, shell, now));
            } else {
                missing.push(format!("{name} · connecting"));
            }
        }
        agents.sort_by(|a, b| {
            (rank(a.status), Reverse(a.updated), &a.key).cmp(&(
                rank(b.status),
                Reverse(b.updated),
                &b.key,
            ))
        });
        (agents, missing.join("    "))
    }
}

fn update(menu: &mut Menu, agents: &[Agent]) {
    let key = menu
        .shown()
        .get(menu.selected)
        .map(|&i| menu.items[i].id.clone());
    menu.items = agents.iter().map(Agent::row).collect();
    menu.selected = key
        .and_then(|id| menu.shown().iter().position(|&i| menu.items[i].id == id))
        .unwrap_or_default();
}

async fn select(
    hub: &Hub,
    board: &mut Board,
    events: &mut mpsc::Receiver<(String, WatchEvent)>,
    menu: &mut Menu,
) -> Result<Option<(Agent, Option<ThreadRef>)>> {
    let _screen = Screen::enter()?;
    let _keys = crate::scheme::keys();
    let mut painter = Painter::default();
    let mut input = EventStream::new();
    loop {
        for _ in 0..32 {
            let Ok((id, event)) = events.try_recv() else {
                break;
            };
            board.apply(id, event);
        }
        let (mut agents, missing) = board.list(hub);
        update(menu, &agents);
        let total = agents.len();
        let needs = agents
            .iter()
            .filter(|a| matches!(a.status, "Approval" | "Input"))
            .count();
        let active = agents
            .iter()
            .filter(|a| matches!(a.status, "Working" | "Goal"))
            .count();
        let waiting = if needs == 1 {
            "1 needs you".into()
        } else {
            format!("{needs} need you")
        };
        let unit = if total == 1 { "thread" } else { "threads" };
        let summary = format!("{waiting} · {active} working · {total} {unit}");
        let mut details = vec![summary.as_str()];
        if !missing.is_empty() {
            details.push(&missing);
        }
        loop {
            let size = panel::draw("Agent dashboard", &details, menu, "Details", &mut painter)?;
            let event = tokio::select! {
                Some((id, event)) = events.recv() => {
                    board.apply(id, event);
                    break;
                }
                event = input.next() => event.context("Input closed")??,
            };
            match panel::respond(menu, event, size) {
                MenuKey::Close => return Ok(None),
                MenuKey::Chose(key) => {
                    let at = menu
                        .items
                        .iter()
                        .position(|row| row.id == key)
                        .context("Thread no longer on the dashboard")?;
                    let selected = agents.swap_remove(at);
                    let parent = selected
                        .parent
                        .as_ref()
                        .and_then(|(id, _)| {
                            agents.iter().find(|a| {
                                a.tab && a.key.env == selected.key.env && &a.key.thread == id
                            })
                        })
                        .map(|p| p.key.clone());
                    return Ok(Some((selected, parent)));
                }
                MenuKey::Moved => {}
            }
        }
    }
}

async fn go_to(key: &ThreadRef) -> Result<()> {
    let block = std::env::var("REX_BLOCK").context("Open the dashboard in Rex")?;
    let (client, _) = Rex::find()
        .owner(&block)
        .await?
        .context("Focus this pane to open a thread")?;
    let key = key.to_string();
    sync::restore(&key)?;
    crate::find::go_to(&key, Some(&client)).await
}

async fn details(env: &Env, agent: Agent, parent: Option<ThreadRef>) -> Result<bool> {
    let config = tokio::time::timeout(Duration::from_secs(3), env.server_config())
        .await
        .ok()
        .and_then(Result::ok);
    let mut location = format!("{} · {}", agent.machine, agent.project);
    if let Some(branch) = &agent.branch {
        location.push_str(&format!(" · {branch}"));
    }
    let mut lines = vec![agent.title, location];
    if let Some((_, parent)) = &agent.parent {
        lines.push(format!("↳ For {parent}"));
    }
    if !agent.provider.is_empty() || !agent.model.is_empty() {
        lines.push(format!("{} · {}", agent.provider, agent.model));
        if let Some(config) = config.as_ref() {
            for window in crate::usage::windows(config, &agent.provider) {
                lines.push(format!("{} · {}% left", window.label, window.left));
            }
        }
    }
    let summary: Vec<_> = lines.iter().map(String::as_str).collect();
    let mut rows = Vec::new();
    if agent.tab {
        rows.push(Item::new("go", "Go to thread in Rex"));
    }
    if parent.is_some() {
        rows.push(Item::new("parent", "Go to parent in Rex"));
    }
    rows.extend([
        Item::new("inspect", "Inspect turns…"),
        Item::new("t3", "Open in T3 Code"),
        Item::new("link", "Copy thread link"),
    ]);
    let title = format!("Thread · {}", agent.status);
    let action = panel::choose(&title, &summary, rows, "Choose").await?;
    let link = crate::link::thread(config.as_ref(), &agent.key.env, &agent.key.thread);
    match action.as_deref() {
        Some("go") => go_to(&agent.key).await?,
        Some("parent") => go_to(&parent.context("Missing parent")?).await?,
        Some("inspect") => {
            let state = env.thread(&agent.key.thread, true).await?;
            crate::inspect::choose(env, &state, &panel::Selection::default()).await?;
            return Ok(false);
        }
        Some("t3") => Rex::find().open_url(&link).await?,
        Some("link") => crate::copy::send(&link).await?,
        _ => return Ok(false),
    }
    Ok(true)
}

pub async fn choose() -> Result<()> {
    let hub = t3::hub();
    ensure!(!hub.envs().is_empty(), "Pair a machine to see its threads");
    let mut events = hub.watch_shells();
    let mut board = Board::default();
    let mut menu = Menu::default();
    while let Some((agent, parent)) = select(&hub, &mut board, &mut events, &mut menu).await? {
        let env = hub.get(&agent.key.env).context("Unknown machine")?;
        if details(&env, agent, parent).await? {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_unread_and_seen_completions_and_keeps_waiting_children() {
        let shell = ShellState::from_snapshot(&json!({"threads":[
            {"id":"a","status":"completed","latestRunId":"r","title":"Main"},
            {"id":"b","status":"completed","latestRunId":"b","settledOverride":"settled","lineage":{"relationshipToParent":"subagent","parentThreadId":"a"}},
            {"id":"c","pendingRuntimeRequest":{"kind":"user_input"},"settledOverride":"settled","lineage":{"relationshipToParent":"subagent","parentThreadId":"a"}},
            {"id":"d","settledOverride":"settled"},
            {"id":"e","archivedAt":"yesterday"},
            {"id":"f","status":"failed","latestRunId":"f"},
            {"id":"g","pendingRuntimeRequest":{"kind":"command_execution"}},
            {"id":"x\nother","title":"bad"}
        ]}));
        let rows = on_machine("a", "Work", &shell, 0);
        assert_eq!(
            rows.iter().map(|a| a.status).collect::<Vec<_>>(),
            ["Done", "Done", "Input", "Failed", "Approval"]
        );
        assert!(!rows[1].tab);
        assert!(rows[2].tab);
        assert_eq!(rows[1].parent.as_ref().unwrap().1, "Main");
        assert!(rank(rows[2].status) < rank(rows[0].status));
    }

    #[test]
    fn moves_selection_with_the_same_thread_on_the_same_machine() {
        let shell = ShellState::from_snapshot(&json!({"threads":[{"id":"t","title":"Build"}]}));
        let mut agents = on_machine("one", "One", &shell, 0);
        agents.extend(on_machine("two", "Two", &shell, 0));
        let mut menu = Menu::default();
        update(&mut menu, &agents);
        menu.filter = "build".into();
        menu.selected = 1;
        agents.reverse();
        update(&mut menu, &agents);
        assert_eq!(menu.selected, 0);
        assert_eq!(menu.items[menu.shown()[menu.selected]].id, "two/t");
        assert_eq!(menu.filter, "build");
    }

    #[test]
    fn visual_snapshot_counts_empty_machines_and_distinguishes_duplicate_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("envs.json"),
            json!({"version":1,"home":"alpha","machines":[
                {"id":"alpha","label":"Mac","via":"link"},
                {"id":"beta","label":"Mac","via":"link"}
            ]})
            .to_string(),
        )
        .unwrap();
        let hub = Hub::load(dir.path());
        let mut board = Board::default();
        let snapshot = |threads: Value| {
            WatchEvent::Item(json!({
                "kind": "snapshot", "snapshot": {"snapshotSequence":1,"threads":threads}
            }))
        };
        board.apply("alpha".into(), snapshot(json!([])));
        let data = board.snapshot(&hub);
        assert_eq!(data["machines"][0]["status"], "live");
        assert_eq!(data["machines"][1]["status"], "connecting");
        board.apply("beta".into(), snapshot(json!([{"id":"t"}])));
        board.apply("alpha".into(), WatchEvent::Failed("unreachable".into()));
        let data = board.snapshot(&hub);
        assert_eq!(data["machines"][0]["status"], "offline");
        assert_eq!(data["machines"][1]["status"], "live");
        assert_eq!(data["agents"][0]["env"], "beta");
        assert_eq!(data["agents"][0]["id"], "beta/t");
    }

    #[test]
    fn reconnecting_machine_does_not_hide_another_machine_or_lose_its_cursor() {
        let mut board = Board::default();
        for id in ["one", "two"] {
            board.apply(id.into(),WatchEvent::Item(json!({"kind":"snapshot","snapshot":{"snapshotSequence":4,"threads":[{"id":"t"}]}})));
        }
        board.apply(
            "two".into(),
            WatchEvent::Reconnecting {
                reason: "lost".into(),
                retry_in: Duration::from_secs(1),
            },
        );
        assert!(board.offline.contains_key("two"));
        assert!(!board.offline.contains_key("one"));
        board.apply(
            "two".into(),
            WatchEvent::Item(json!({"kind":"thread.updated","sequence":5,"thread":{"id":"other"}})),
        );
        assert!(board.offline.is_empty());
        assert_eq!(board.shells["two"].threads.len(), 2);
        assert_eq!(board.shells["one"].threads.len(), 1);
    }
}
