use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crossterm::event::EventStream;
use futures_util::StreamExt;
use serde_json::Value;
use t3client::env::{Env, WatchEvent};
use t3client::hub::{Hub, ThreadRef};
use t3client::inbox;
use t3client::projection::ShellState;
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthStr;

use crate::chat::{BLUE, BOLD, DIM, GREEN, RED, RESET, YELLOW, fit, one_line};
use crate::panel::{self, Screen};
use crate::picker::{INVERSE, Item, Menu, MenuKey};
use crate::rex::Rex;
use crate::{sync, t3};

struct Agent {
    key: ThreadRef,
    machine: String,
    title: String,
    project: String,
    project_id: String,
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
        let project_id = t["projectId"].as_str().unwrap_or_default();
        let project = one_line(inbox::project_title(Some(shell), project_id));
        let model = &t["modelSelection"];
        agents.push(Agent {
            key: ThreadRef::new(env, id),
            machine: one_line(machine),
            title: title(t),
            project: if project.is_empty() {
                "Project".into()
            } else {
                project
            },
            project_id: project_id.to_string(),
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
    fn heading(&self) -> &'static str {
        match self.status {
            "Approval" => "Needs approval",
            "Input" => "Needs input",
            "Done" => "Completed",
            other => other,
        }
    }

    fn row(&self) -> Item {
        let label = match self.parent {
            Some(_) => format!("↳ {}", self.title),
            None => self.title.clone(),
        };
        let mut row = Item::new(self.key.to_string(), label);
        row.section = Some(format!(
            "{} {} {} {}",
            self.heading(),
            self.project,
            self.machine,
            self.parent
                .as_ref()
                .map(|(_, title)| title.as_str())
                .unwrap_or_default()
        ));
        let mut parts = Vec::new();
        if let Some(branch) = self.branch.as_deref().filter(|s| !s.is_empty()) {
            parts.push(branch);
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

fn order(agents: &mut [Agent]) {
    agents.sort_by_cached_key(|a| {
        (
            rank(a.status),
            a.status,
            a.project.to_lowercase(),
            a.machine.to_lowercase(),
            a.key.env.clone(),
            a.project_id.clone(),
            Reverse(a.updated),
            a.key.thread.clone(),
        )
    });
}

fn status_line(agent: &Agent, count: usize, width: usize) -> String {
    let color = match agent.status {
        "Approval" | "Input" | "Limited" => YELLOW,
        "Failed" => RED,
        "Working" | "Goal" => GREEN,
        _ => BLUE,
    };
    let title = fit(&format!("{}  {count}", agent.heading()), width - 2);
    let rule = "─".repeat(width.saturating_sub(title.width() + 4));
    format!(
        "{color}● {BOLD}{title}{RESET}{}{DIM}{rule}{RESET}",
        if rule.is_empty() { "" } else { "  " }
    )
}

fn project_line(agent: &Agent, width: usize) -> String {
    let title = fit(&agent.project, width - 2);
    let room = width.saturating_sub(title.width() + 5);
    let machine = if room >= 4 {
        format!(" · {}", fit(&agent.machine, room))
    } else {
        String::new()
    };
    format!("  {BOLD}{title}{RESET}{DIM}{machine}{RESET}")
}

fn thread_line(item: &Item, selected: bool, width: usize) -> String {
    let room = width - 6;
    let title = fit(&item.label, room);
    let available = room.saturating_sub(title.width() + 2);
    let note = if available >= 12 && !item.detail.is_empty() {
        let mut full = item.detail.as_str();
        while full.width() > available
            && let Some((shorter, _)) = full.rsplit_once(" · ")
        {
            full = shorter;
        }
        let detail = fit(full, available);
        let pad = " ".repeat(available + 2 - detail.width());
        format!("{pad}{DIM}{detail}{RESET}")
    } else {
        String::new()
    };
    if selected {
        format!("    {BLUE}›{RESET} {INVERSE}{BOLD}{title}{RESET}{note}")
    } else {
        format!("      {title}{note}")
    }
}

fn dashboard(
    agents: &[Agent],
    menu: &mut Menu,
    top: u16,
    width: usize,
    height: usize,
) -> Vec<String> {
    let shown = menu.shown();
    let mut rows = Vec::new();
    let mut clicks = Vec::new();
    if shown.is_empty() {
        menu.set_clicks(clicks);
        let message = if agents.is_empty() {
            "No active threads"
        } else {
            "No matches"
        };
        return vec![format!("{DIM}{}{RESET}", fit(message, width))];
    }
    let mut counts = HashMap::new();
    for &i in &shown {
        *counts.entry(agents[i].status).or_default() += 1usize;
    }
    let at = |n: usize| &agents[shown[n]];
    let headers = |a: &Agent, b: &Agent| {
        if a.status != b.status {
            2
        } else {
            usize::from(a.project_id != b.project_id || a.key.env != b.key.env)
        }
    };
    let mut start = menu.selected;
    let mut used = 3;
    while start > 0 {
        used += 1 + headers(at(start - 1), at(start));
        if used > height {
            break;
        }
        start -= 1;
    }
    for (n, &i) in shown.iter().enumerate().skip(start) {
        let a = &agents[i];
        let extra = if n == start { 2 } else { headers(at(n - 1), a) };
        if rows.len() + extra >= height {
            if n != start {
                break;
            }
            if height == 2 {
                let text = fit(&format!("{} · {}", a.heading(), a.project), width);
                rows.push(format!("{BOLD}{text}{RESET}"));
            }
        } else {
            if extra == 2 {
                rows.push(status_line(a, counts[a.status], width));
            }
            if extra > 0 {
                rows.push(project_line(a, width));
            }
        }
        clicks.push((top + rows.len() as u16, i));
        rows.push(thread_line(&menu.items[i], n == menu.selected, width));
    }
    menu.set_clicks(clicks);
    rows
}

#[derive(Default)]
struct Board {
    shells: HashMap<String, ShellState>,
    offline: HashMap<String, String>,
}

impl Board {
    fn apply(&mut self, id: String, event: WatchEvent) {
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
        order(&mut agents);
        (agents, missing.join("    "))
    }
}

fn update(menu: &mut Menu, agents: &[Agent], keep_selection: bool) {
    let key = if keep_selection {
        menu.shown()
            .get(menu.selected)
            .map(|&i| menu.items[i].id.clone())
    } else {
        None
    };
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
    let mut input = EventStream::new();
    let mut keep_selection = !menu.items.is_empty();
    loop {
        for _ in 0..32 {
            let Ok((id, event)) = events.try_recv() else {
                break;
            };
            board.apply(id, event);
        }
        let (mut agents, missing) = board.list(hub);
        update(menu, &agents, keep_selection);
        keep_selection |= missing.is_empty();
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
            let size = panel::draw_with(
                "Agent dashboard",
                &details,
                menu,
                "Details",
                |menu, top, width, height| dashboard(&agents, menu, top, width, height),
            )?;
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
                MenuKey::Moved => keep_selection = true,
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
    if panel::View::find("inspect").is_some() {
        rows.push(Item::new("inspect", "Inspect turns…"));
    }
    rows.extend([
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
            panel::View::find("inspect")
                .expect("registered inspector")
                .show(env, &state, &panel::Selection::default())
                .await?;
            return Ok(false);
        }
        Some("t3") => Rex::find().open_url(&link).await?,
        Some("link") => crate::term::copy(&link).await?,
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
    use serde_json::json;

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
    fn status_then_project_then_recent_threads_with_pinned_headings() {
        let shell = ShellState::from_snapshot(&json!({
            "projects":[{"id":"a","title":"Atlas"},{"id":"b","title":"Basin"}],
            "threads":[
                {"id":"b","projectId":"b","title":"Build","branch":"feat/radar"},
                {"id":"a","projectId":"a","title":"Old"},
                {"id":"c","projectId":"a","title":"New"},
                {"id":"d","projectId":"b","title":"Review","pendingRuntimeRequest":{"kind":"user_input"}}
            ]
        }));
        let mut agents = on_machine("studio", "Studio", &shell, 0);
        agents[0].updated = 30;
        agents[2].updated = 20;
        order(&mut agents);
        let mut menu = Menu::default();
        update(&mut menu, &agents, true);
        let frame = dashboard(&agents, &mut menu, 3, 64, 20);
        let text = crate::render::strip_ansi(&frame.join("\n"));
        let rows: Vec<_> = text.lines().collect();
        assert_eq!(rows.len(), 9);
        assert!(rows[0].contains("Needs input  1"));
        assert_eq!(rows[1], "  Basin · Studio");
        assert!(rows[2].contains("Review"));
        assert!(rows[3].contains("Idle  3"));
        assert_eq!(rows[4], "  Atlas · Studio");
        assert_eq!(rows[5].trim(), "New");
        assert_eq!(rows[6].trim(), "Old");
        assert_eq!(rows[7], "  Basin · Studio");
        assert!(rows[8].contains("Build"));
        assert_eq!(menu.click(7), None);
        assert_eq!(menu.click(8).as_deref(), Some("studio/c"));
        menu.selected = 3;
        for width in [12, 28, 90] {
            for height in 1..=10 {
                let frame = dashboard(&agents, &mut menu, 3, width, height);
                assert!(frame.len() <= height);
                assert!(
                    frame
                        .iter()
                        .all(|l| crate::render::visible_width(l) <= width)
                );
                assert!(
                    frame
                        .iter()
                        .any(|l| l.contains("Build") && l.contains(INVERSE))
                );
                if height >= 3 {
                    assert!(frame.iter().any(|l| l.contains("Idle")));
                    assert!(frame.iter().any(|l| l.contains("Basin")));
                }
            }
        }
        menu.selected = 0;
        menu.filter = "studio basin radar idle".into();
        let frame = dashboard(&agents, &mut menu, 3, 50, 10);
        assert_eq!(frame.len(), 3);
        assert!(frame[0].contains("Idle  1"));
        assert_eq!(menu.click(5).as_deref(), Some("studio/b"));
        assert_eq!(menu.click(8), None);
        menu.filter = "nothing".into();
        assert!(dashboard(&agents, &mut menu, 3, 50, 10)[0].contains("No matches"));
        assert_eq!(menu.click(5), None);
    }

    #[test]
    fn matching_project_titles_do_not_mix_machines_or_repository_ids() {
        let shell = ShellState::from_snapshot(&json!({
            "projects":[{"id":"a","title":"Atlas"},{"id":"b","title":"Atlas"}],
            "threads":[{"id":"t","projectId":"a"},{"id":"s","projectId":"b"}]
        }));
        let mut agents = on_machine("a", "Studio", &shell, 0);
        agents.extend(on_machine("b", "Laptop", &shell, 0));
        order(&mut agents);
        let mut menu = Menu::default();
        update(&mut menu, &agents, true);
        let frame = dashboard(&agents, &mut menu, 0, 80, 12).join("\n");
        assert_eq!(frame.matches("Atlas").count(), 4);
        assert_eq!(frame.matches("Studio").count(), 2);
        assert_eq!(frame.matches("Laptop").count(), 2);
    }

    #[test]
    fn urgent_threads_start_at_the_cursor_even_when_their_machine_connects_last() {
        let shell = ShellState::from_snapshot(&json!({"threads":[{"id":"t"}]}));
        let mut agents = on_machine("one", "One", &shell, 0);
        let mut menu = Menu::default();
        update(&mut menu, &agents, false);
        let mut second = on_machine("two", "Two", &shell, 0);
        second[0].status = "Approval";
        agents.extend(second);
        order(&mut agents);
        update(&mut menu, &agents, false);
        assert_eq!(menu.items[menu.selected].id, "two/t");
    }

    #[test]
    fn moves_selection_with_the_same_thread_on_the_same_machine() {
        let shell = ShellState::from_snapshot(&json!({"threads":[{"id":"t","title":"Build"}]}));
        let mut agents = on_machine("one", "One", &shell, 0);
        agents.extend(on_machine("two", "Two", &shell, 0));
        let mut menu = Menu::default();
        update(&mut menu, &agents, true);
        menu.filter = "build".into();
        menu.selected = 1;
        agents.reverse();
        update(&mut menu, &agents, true);
        assert_eq!(menu.selected, 0);
        assert_eq!(menu.items[menu.shown()[menu.selected]].id, "two/t");
        assert_eq!(menu.filter, "build");
    }

    #[test]
    fn dashboard_tracks_empty_machines_and_distinguishes_duplicate_names() {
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
        let (rows, missing) = board.list(&hub);
        assert!(rows.is_empty());
        assert_eq!(missing, "Mac · connecting");
        board.apply("beta".into(), snapshot(json!([{"id":"t"}])));
        board.apply("alpha".into(), WatchEvent::Failed("unreachable".into()));
        let (rows, missing) = board.list(&hub);
        assert_eq!(missing, "Mac · unreachable");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key.to_string(), "beta/t");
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
