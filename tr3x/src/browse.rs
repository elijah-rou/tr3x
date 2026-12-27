use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use t3client::projection::ThreadState;
use t3client::transcript::{self, BlockKind};

use crate::rex::{Rex, lua_str};
use crate::t3;

/// The pane's block label, which finds it again.
const LABEL: &str = "Viewer";
/// What the pane was called before.
const OLD_LABELS: [&str; 2] = ["Browser", "Beside"];
/// The thread's share of the window beside Leaf.
const RATIO: f64 = 0.42;
/// The native Rex file browser pane's label, flavor and split ratio.
const FILES_LABEL: &str = "Files";
const FILES_FLAVOR: &str = "com.superlogical.fs.browser";
const FILES_RATIO: f64 = 0.55;
/// How many links the picker lists.
const MOST: usize = 40;
/// The http(s) URLs in `text`, in order, without trailing punctuation.
fn urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = ["https://", "http://"]
        .iter()
        .filter_map(|s| rest.find(s))
        .min()
    {
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || "<>\"'`|)]".contains(c))
            .unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_']);
        if url
            .split_once("://")
            .is_some_and(|(_, rest)| !rest.is_empty())
        {
            out.push(url.to_string());
        }
        rest = &tail[end.max(1)..];
    }
    out
}

/// A link's title in the picker: the address without its scheme.
fn short(url: &str) -> String {
    let bare = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let mut s: String = bare.chars().take(80).collect();
    if bare.chars().count() > 80 {
        s.push('…');
    }
    s
}

/// The thread's HTML previews, links and documents as `rex.ui.pick` items, newest first, each
/// once. HTML previews only where T3 keeps their pages on this machine.
pub fn items_in(state: &ThreadState, state_dir: Option<&Path>) -> Vec<Value> {
    ranked_in(state, state_dir)
        .into_iter()
        .map(|(_, v)| v)
        .collect()
}

/// [`items_in`], each with its age: how many blocks back from the newest it was mentioned.
/// Within a message, in the order it mentions them.
fn ranked_in(state: &ThreadState, state_dir: Option<&Path>) -> Vec<(usize, Value)> {
    let attachments = state_dir.map(|d| d.join("attachments"));
    let embeds = crate::media::embeds(state);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (age, block) in transcript::blocks(state).iter().rev().enumerate() {
        if out.len() >= MOST {
            break;
        }
        if let Some(embed) = embeds.get(&block.item_id) {
            if let Some(dir) = attachments.as_ref().filter(|_| embed.safe()) {
                let file = dir.join(format!("{}.html", embed.attachment));
                let id = file.to_string_lossy().into_owned();
                if file.is_file() && seen.insert(id.clone()) {
                    out.push((
                        age,
                        json!({"id": id, "title": embed.title, "icon": "document"}),
                    ));
                }
            }
            continue;
        }
        if !matches!(block.kind, BlockKind::User | BlockKind::Assistant) {
            continue;
        }
        let body = &block.body;
        let mut here: Vec<(usize, String, Value)> = Vec::new();
        let leaf = crate::leaf::usable().is_some();
        for url in urls(body) {
            let at = body.find(&url).unwrap_or(0);
            let item = match crate::leaf::pull_request(&url).filter(|_| leaf) {
                Some((repo, n)) => {
                    json!({"id": format!("pr:{url}"), "title": format!("Pull Request #{n}"), "subtitle": repo, "icon": "branch"})
                }
                None => json!({"id": url, "title": short(&url), "icon": "globe"}),
            };
            here.push((at, url, item));
        }
        for path in crate::leaf::paths(body) {
            let id = path.to_string_lossy().into_owned();
            let at = body.find(&id).unwrap_or(0);
            here.push((at, id, crate::leaf::file_item(&path)));
        }
        here.sort_by_key(|(at, ..)| *at);
        for (_, id, item) in here {
            if out.len() < MOST && seen.insert(id) {
                out.push((age, item));
            }
        }
    }
    out
}

/// What the viewer has open for `thread` first, the one showing at the top, each marked.
fn open_first(thread: &str, mut items: Vec<Value>) -> Vec<Value> {
    let kept = crate::viewer::for_thread(thread);
    let mut top = Vec::new();
    for (i, k) in kept.iter().enumerate() {
        let mark = if i == 0 { "Showing" } else { "Open" };
        let mut item = match items.iter().position(|v| v["id"] == k.id.as_str()) {
            Some(at) => items.remove(at),
            None => json!({"id": k.id, "title": k.title, "icon": icon_for(&k.id)}),
        };
        item["subtitle"] = json!(mark);
        top.push(item);
    }
    top.extend(items);
    top
}

/// The icon for a picker id with no item of its own.
fn icon_for(id: &str) -> &'static str {
    match id.split_once(':').map(|(kind, _)| kind) {
        Some("diff") => "code",
        Some("pr") => "branch",
        Some("sim") => "package",
        Some("http" | "https") => "globe",
        _ => "document",
    }
}

/// How many blocks back the thread last edited a file, if it has.
fn last_edit(state: &ThreadState) -> Option<usize> {
    transcript::blocks(state)
        .iter()
        .rev()
        .position(|b| b.kind == BlockKind::Tool && b.item_type == "file_change")
}

/// The picker's items, most likely wanted first: whatever the conversation touched last. The
/// thread's changes rank by its last file edit, its pull request by its last mention, and a
/// simulator comes last.
fn rank(state: &ThreadState, extras: Vec<Value>, mentioned: Vec<(usize, Value)>) -> Vec<Value> {
    let blocks = transcript::blocks(state);
    let mentioned_at = |needle: &str| {
        blocks.iter().rev().position(|b| {
            matches!(b.kind, BlockKind::User | BlockKind::Assistant) && b.body.contains(needle)
        })
    };
    let mut all: Vec<(usize, usize, Value)> = Vec::new();
    for item in extras {
        let id = item["id"].as_str().unwrap_or_default();
        // Behind anything the conversation mentioned when the thread never touched it.
        let age = if id.starts_with("diff:") {
            last_edit(state).unwrap_or(usize::MAX - 2)
        } else if let Some(url) = id.strip_prefix("pr:") {
            mentioned_at(url).unwrap_or(usize::MAX - 1)
        } else {
            usize::MAX
        };
        all.push((age, 0, item));
    }
    all.extend(mentioned.into_iter().map(|(age, v)| (age, 1, v)));
    // Stable: within a block, the thread's own things, then mentions in order.
    all.sort_by_key(|(age, own, _)| (*age, *own));
    // The linked pull request can be mentioned too: keep it where it ranks best.
    let mut seen = HashSet::new();
    all.into_iter()
        .map(|(.., v)| v)
        .filter(|v| seen.insert(v["id"].as_str().unwrap_or_default().to_string()))
        .collect()
}

/// [`items_in`] for a thread, `env/thread`, fetched from its machine.
pub async fn items(thread: &str) -> Result<Vec<Value>> {
    let (client, r) = t3::thread(thread)?;
    let state = client.thread(&r.thread, true).await?;
    let own = extras(&client, &state).await;
    let mentioned = ranked_in(&state, client.state_dir().as_deref());
    Ok(open_first(thread, rank(&state, own, mentioned)))
}

/// The thread's changes, pull request and a simulator, when Leaf can show them.
pub async fn extras(client: &t3client::env::Env, state: &ThreadState) -> Vec<Value> {
    let thread = state.thread();
    let folder = thread_folder(client, thread).await;
    crate::leaf::extras(thread, folder.as_deref()).await
}

/// The thread's worktree or project folder on its machine.
async fn thread_folder(client: &t3client::env::Env, thread: &Value) -> Option<String> {
    if let Some(dir) = thread["worktreePath"].as_str() {
        return Some(dir.to_string());
    }
    let id = thread["projectId"].as_str()?;
    let shell = client.shell().await.ok()?;
    shell
        .projects
        .iter()
        .find(|p| p["id"] == id)
        .and_then(|p| p["workspaceRoot"].as_str())
        .map(String::from)
}

/// Opens the thread's folder in Rex's native file browser (`com.superlogical.fs.browser`,
/// Rex 1.1.0+) beside the window holding `block`, or focuses one already open there.
pub async fn open_files(block: &str, thread: &str) -> Result<()> {
    let (client, r) = t3::thread(thread)?;
    if !client.is_local() {
        bail!("File browser only opens folders on this machine");
    }
    let folder = match client.shell().await {
        Ok(shell) => {
            if let Some(t) = shell.threads.iter().find(|t| t["id"] == r.thread) {
                t["worktreePath"].as_str().map(String::from).or_else(|| {
                    let pid = t["projectId"].as_str()?;
                    shell
                        .projects
                        .iter()
                        .find(|p| p["id"] == pid)
                        .and_then(|p| p["workspaceRoot"].as_str())
                        .map(String::from)
                })
            } else {
                let state = client.thread(&r.thread, false).await?;
                thread_folder(&client, state.thread()).await
            }
        }
        Err(_) => {
            let state = client.thread(&r.thread, false).await?;
            thread_folder(&client, state.thread()).await
        }
    };
    let dir = folder.context("This thread has no folder")?;
    let path = Path::new(&dir);
    if !path.is_absolute() || !path.is_dir() {
        bail!("This thread's folder isn't on this machine");
    }
    let _lock = lock(
        &crate::state::dir().join("browse-open.lock"),
        Duration::from_secs(5),
    )
    .await
    .context("Another pane is still opening; try again")?;
    let rex = Rex::find();
    let session = rex
        .session_of(block)
        .await
        .context("Couldn't find this pane in Rex")?;
    let window = find_window(&rex, &session, |w| {
        blocks(w).any(|b| b["block_id"] == block)
    })
    .await?;
    if let Some(pane) = blocks(&window)
        .find(|b| b["flavor"] == FILES_FLAVOR)
        .and_then(|b| b["block_id"].as_str())
    {
        let focus = json!({"session_id": session, "block_id": pane}).to_string();
        rex.call("session.focus_block", &focus).await?;
        return rex.show_on_phones(&session).await;
    }
    let script = files_split_script(&anchor(&window, block), &dir);
    if let Err(err) = rex.lua(&session, &script).await {
        let msg = format!("{err:#}");
        if is_unsupported_files_error(&msg) {
            bail!("Update Rex to 1.1.0 or later to browse files in a pane");
        }
        return Err(err);
    }
    rex.show_on_phones(&session).await
}

fn files_split_script(anchor: &str, dir: &str) -> String {
    let data = json!({
        "anchor": anchor,
        "ratio": FILES_RATIO,
        "label": FILES_LABEL,
        "flavor": FILES_FLAVOR,
        "dir": dir,
    });
    format!(
        r#"local d = rex.json.decode({})
local _, err = rex.session.new_split{{ anchor_id = d.anchor, direction = "horizontal",
  side = "after", ratio = d.ratio, focus = true,
  layout = {{ block = {{ flavor = d.flavor, label = d.label,
    options = {{ working_dir = d.dir }} }} }} }}
rex.session.disown_block{{}}
if err then error(err, 0) end
return {{}}"#,
        lua_str(&data.to_string())
    )
}

fn is_unsupported_files_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    (lower.contains("flavor") || lower.contains("creator") || lower.contains(FILES_FLAVOR))
        && (lower.contains("unknown")
            || lower.contains("unsupported")
            || lower.contains("not found")
            || lower.contains("no creator"))
}

/// Opens the thread's first item whose id starts with `kind`, as `diff:` or `sim:`.
pub async fn open_kind(block: &str, thread: &str, kind: &str, missing: &str) -> Result<()> {
    if crate::leaf::usable().is_none() {
        bail!(
            "Leaf shows this beside the thread. Install it: {}",
            crate::leaf::INSTALL
        );
    }
    let items = items(thread).await?;
    let id = items
        .iter()
        .filter_map(|i| i["id"].as_str())
        .find(|id| id.starts_with(kind))
        .with_context(|| missing.to_string())?;
    open(block, id).await
}

pub async fn print_items(thread: &str) -> Result<()> {
    println!("{}", Value::Array(items(thread).await?));
    Ok(())
}

fn target(raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Give an address to open");
    }
    let refuse = || anyhow::anyhow!("Enter an HTTP or HTTPS address or an HTML file");
    if raw.starts_with('-') || raw.chars().any(char::is_control) {
        return Err(refuse());
    }
    if raw.starts_with("//") {
        return Err(refuse());
    }
    if raw.starts_with('/') {
        return Ok(raw.to_string());
    }
    let lower = raw.to_ascii_lowercase();
    if ["http://", "https://"].iter().any(|s| lower.starts_with(s)) {
        let rest = raw.split_once("://").map(|(_, r)| r).unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if host.is_empty() || raw.contains(char::is_whitespace) {
            return Err(refuse());
        }
        return Ok(raw.to_string());
    }
    if lower.starts_with("file:///") {
        let path = raw["file://".len()..]
            .split(['?', '#'])
            .next()
            .unwrap_or_default();
        let path = unescape(path);
        if path.chars().any(char::is_control) || path.starts_with("//") {
            return Err(refuse());
        }
        return Ok(path);
    }
    // `host` or `host:port`, then a path, given a scheme so no `name:` reads as one.
    let host = raw.split(['/', '?', '#']).next().unwrap_or_default();
    let ok = !raw.contains(char::is_whitespace)
        && match host.split_once(':') {
            None => !host.is_empty(),
            Some((name, port)) => {
                !name.is_empty()
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|p| p > 0)
            }
        };
    if !ok {
        return Err(refuse());
    }
    Ok(format!("http://{raw}"))
}

/// `%XX` escapes in a file URL's path.
fn unescape(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct LeafLock {
    file: std::fs::File,
}

impl Drop for LeafLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

async fn lock(path: &Path, wait: Duration) -> Result<LeafLock> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let until = tokio::time::Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(LeafLock { file }),
            Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
            Err(std::fs::TryLockError::WouldBlock) => {
                if tokio::time::Instant::now() >= until {
                    bail!("timed out waiting for {}", path.display());
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

fn check_html(path: &Path) -> Result<()> {
    let html = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"));
    anyhow::ensure!(
        html && path.symlink_metadata().is_ok_and(|m| m.is_file()),
        "Choose a regular HTML file to open on your device"
    );
    Ok(())
}

pub async fn open(block: &str, raw: &str) -> Result<()> {
    use crate::leaf::Target;
    let picked = match Target::parse(raw)? {
        Some(t) => t,
        None => Target::Web(target(raw)?),
    };
    let url = match picked {
        Target::Web(url) => match crate::leaf::for_web() {
            Some(leaf) => return open_leaf(block, &leaf, Target::Web(url)).await,
            None => url,
        },
        other => match crate::leaf::usable() {
            Some(leaf) => return open_leaf(block, &leaf, other).await,
            None => bail!(
                "Leaf shows this beside the thread. Install it: {}",
                crate::leaf::INSTALL
            ),
        },
    };
    if url.starts_with('/') {
        check_html(Path::new(&url))?;
    }
    let rex = Rex::find();
    let (client, _) = rex
        .owner(block)
        .await?
        .context("Focus this pane in Rex to open the page on your device")?;
    rex.run(&["-C", &client, "open", "--", &url], None)
        .await
        .map(drop)
}

/// Opens `target` in Leaf beside the thread in the window holding `block`, in place of
/// whatever the pane showed.
async fn open_leaf(block: &str, leaf: &Path, target: crate::leaf::Target) -> Result<()> {
    use crate::viewer::{self, Kept};
    let key = target.key();
    let title = target.title();
    let target = match target {
        // Leaf's browser takes addresses; an HTML file goes as a file URL.
        crate::leaf::Target::Web(path) if path.starts_with('/') => crate::leaf::Target::Web(
            format!("file://{}", path.replace('%', "%25").replace(' ', "%20")),
        ),
        t => t,
    };
    let _lock = lock(
        &crate::state::dir().join("browse-open.lock"),
        Duration::from_secs(5),
    )
    .await
    .context("Something else is still opening; try again")?;
    let rex = Rex::find();
    let session = rex
        .session_of(block)
        .await
        .context("Couldn't find this pane in Rex")?;
    let view = rex.inspect(&session).await?;
    let window = view["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|w| blocks(w).any(|b| b["block_id"] == block))
        .cloned()
        .context("Go to a T3 thread first")?;
    let wid = window["window_id"].as_str().unwrap_or_default().to_string();
    let thread = blocks(&window)
        .filter_map(|b| b["label"].as_str()?.strip_prefix("t3:"))
        .next()
        .map(str::to_string);
    let windows: HashSet<String> = view["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["window_id"].as_str().map(str::to_string))
        .collect();
    let session_arg = json!({"session_id": session}).to_string();
    let alive: HashSet<String> = rex.call("session.list_blocks", &session_arg).await?["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["block_id"].as_str().map(str::to_string))
        .collect();
    let visible: Vec<String> = blocks(&window)
        .filter(|b| b["label"] == LABEL || OLD_LABELS.iter().any(|l| b["label"] == *l))
        .filter_map(|b| b["block_id"].as_str().map(str::to_string))
        .collect();
    let mut kept = viewer::load();
    kept.retain(|k| k.session != session || alive.contains(&k.block));
    let call = |method: &'static str, args: Value| {
        let rex = &rex;
        async move { rex.call(method, &args.to_string()).await }
    };
    // Showing it already: go to it.
    if let Some(v) = visible
        .iter()
        .find(|v| kept.iter().any(|k| &k.block == *v && k.id == key))
    {
        call(
            "session.focus_block",
            json!({"session_id": session, "block_id": v}),
        )
        .await?;
        if let Some(k) = kept.iter_mut().find(|k| &k.block == v) {
            k.used = viewer::now();
        }
        viewer::save(&kept);
        return rex.show_on_phones(&session).await;
    }
    let reuse = kept
        .iter()
        .find(|k| k.window == wid && k.id == key && !visible.contains(&k.block))
        .map(|k| k.block.clone());
    let before: HashSet<String> = blocks(&window)
        .filter_map(|b| b["block_id"].as_str().map(str::to_string))
        .collect();
    // In the pane's place: beside it, then it goes, so the new one takes its space.
    let shown = match (&reuse, visible.first()) {
        (Some(r), Some(v)) => {
            call(
                "session.move_block",
                json!({"session_id": session, "block_id": r, "anchor_block_id": v}),
            )
            .await?;
            r.clone()
        }
        (Some(r), None) => {
            call("session.move_block", json!({"session_id": session, "block_id": r, "anchor_block_id": block, "ratio": RATIO})).await?;
            r.clone()
        }
        (None, v) => {
            let (anchor, ratio) = match v {
                Some(v) => (v.clone(), 0.5),
                None => (anchor(&window, block), RATIO),
            };
            let (argv, dir) = crate::leaf::argv(leaf, &target);
            let data = json!({
                "anchor": anchor,
                "ratio": ratio,
                "label": LABEL,
                "argv": argv,
                "cwd": dir.map(|d| d.to_string_lossy().into_owned()),
            });
            let script = format!(
                r#"local d = rex.json.decode({})
local options = {{ shell = "none", login = false, command = d.argv }}
if type(d.cwd) == "string" then options.cwd = d.cwd end
local _, err = rex.session.new_split{{ anchor_id = d.anchor, direction = "horizontal",
  side = "after", ratio = d.ratio, focus = true,
  layout = {{ block = {{ flavor = "com.superlogical.terminal.shell", label = d.label,
    options = options }} }} }}
rex.session.disown_block{{}}
if err then error(err, 0) end
return {{}}"#,
                lua_str(&data.to_string())
            );
            rex.lua(&session, &script).await?;
            let after = find_window(&rex, &session, |w| w["window_id"] == wid.as_str()).await?;
            blocks(&after)
                .filter(|b| b["label"] == LABEL)
                .filter_map(|b| b["block_id"].as_str())
                .find(|b| !before.contains(*b))
                .context("The pane didn't open")?
                .to_string()
        }
    };
    // What showed before: kept out of sight when it's Leaf's, else closed.
    for v in &visible {
        let args = json!({"session_id": session, "block_id": v});
        if kept.iter().any(|k| &k.block == v) {
            call("session.detach_block", args).await?;
        } else {
            call("block.close", args).await?;
        }
    }
    call(
        "session.focus_block",
        json!({"session_id": session, "block_id": shown}),
    )
    .await?;
    kept.retain(|k| k.block != shown);
    kept.push(Kept {
        block: shown.clone(),
        session: session.clone(),
        window: wid,
        thread,
        id: key,
        title,
        used: viewer::now(),
    });
    let (kept, close) = viewer::prune(
        &session,
        kept,
        &alive_with(&alive, &shown),
        &windows,
        &HashSet::from([shown]),
    );
    for b in close {
        let _ = call("block.close", json!({"session_id": session, "block_id": b})).await;
    }
    viewer::save(&kept);
    rex.show_on_phones(&session).await
}

fn alive_with(alive: &HashSet<String>, block: &str) -> HashSet<String> {
    let mut alive = alive.clone();
    alive.insert(block.to_string());
    alive
}

async fn find_window(rex: &Rex, session: &str, find: impl Fn(&Value) -> bool) -> Result<Value> {
    let view = rex.inspect(session).await?;
    view["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|w| find(w))
        .cloned()
        .context("Go to a T3 thread first")
}

/// What Leaf splits off: the window's whole tiled layout, so it runs full height beside
/// the conversation and a Reply pane under it alike.
fn anchor(window: &Value, block: &str) -> String {
    window["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|l| l["kind"] != "floating")
        .find_map(|l| {
            l["layout"]["split"]["split_id"]
                .as_str()
                .or(l["layout"]["block_id"].as_str())
        })
        .unwrap_or(block)
        .to_string()
}

fn blocks(window: &Value) -> impl Iterator<Item = &Value> {
    window["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|l| l["blocks"].as_array().into_iter().flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_urls_in_prose_and_markdown() {
        let text = "See https://a.dev/x. Also [docs](https://b.dev/y?q=1) and \
                    `http://localhost:3000/` or <https://c.dev>, then https:// alone.";
        assert_eq!(
            urls(text),
            [
                "https://a.dev/x",
                "https://b.dev/y?q=1",
                "http://localhost:3000/",
                "https://c.dev"
            ]
        );
    }

    #[test]
    fn opens_web_addresses_and_files_only() {
        for ok in ["https://x.dev", "HTTP://x.dev", "/tmp/a.html"] {
            assert_eq!(target(ok).unwrap(), ok);
        }
        for bare in ["localhost:3000", "localhost:3000/a?b", "example.com"] {
            assert_eq!(target(bare).unwrap(), format!("http://{bare}"));
        }
        assert_eq!(
            target("javascript:1/alert(1)").unwrap(),
            "http://javascript:1/alert(1)"
        );
        assert_eq!(target("file:///tmp/a%20b.html").unwrap(), "/tmp/a b.html");
        assert_eq!(target("file:///tmp/a.html#x").unwrap(), "/tmp/a.html");
        for bad in [
            "",
            " ",
            "javascript:alert(1)",
            "javascript:0;alert(1)",
            "java\tscript:alert(1)",
            "ssh://x",
            "vscode://file/x",
            "file://host/x",
            "file://javascript:alert(1)",
            "--allow-clipboard-read",
            "localhost:99999",
            "file:///tmp/a%00b.html",
            "foo bar",
            "http://",
            "http:///path",
            "https://a b",
            "//evil.dev/x",
            "file:////evil.dev/x",
            "file:///%2fevil.dev/x",
        ] {
            assert!(target(bad).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn opening_leaf_waits_for_a_previous_request() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.lock");
        let held = lock(&path, Duration::ZERO).await.unwrap();
        assert!(lock(&path, Duration::from_millis(100)).await.is_err());
        let inherited = held.file.try_clone().unwrap();
        drop(held);
        let _next = lock(&path, Duration::ZERO).await.unwrap();
        drop(inherited);
    }

    #[test]
    fn only_regular_html_files_can_be_sent_to_the_client() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("page.HTML");
        let other = dir.path().join("document.txt");
        let link = dir.path().join("link.htm");
        assert!(check_html(&file).is_err());
        std::fs::write(&file, "page").unwrap();
        std::fs::write(&other, "other").unwrap();
        std::os::unix::fs::symlink(&other, &link).unwrap();
        assert!(check_html(&link).is_err());
        assert!(check_html(&other).is_err());
        assert!(check_html(&file).is_ok());
    }

    #[test]
    fn lists_links_newest_first_once_and_skips_tool_output() {
        let state = ThreadState::from_snapshot(&json!({"projection": {
            "thread": {"id": "t"},
            "runs": [{"id": "r1", "ordinal": 1, "status": "completed"}],
            "turnItems": [
                {"id": "u", "runId": "r1", "ordinal": 1, "type": "user_message",
                    "text": "see https://old.dev"},
                {"id": "c", "runId": "r1", "ordinal": 2, "type": "command_execution",
                    "input": "curl https://tool.dev", "status": "completed"},
                {"id": "a", "runId": "r1", "ordinal": 3, "type": "assistant_message",
                    "text": "Try http://localhost:3000 or https://old.dev", "status": "completed"},
            ],
        }}))
        .unwrap();
        let ids: Vec<String> = items_in(&state, None)
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, ["http://localhost:3000", "https://old.dev"]);
    }

    #[test]
    fn short_titles_drop_the_scheme() {
        assert_eq!(short("https://example.com/"), "example.com");
    }

    #[test]
    fn splits_off_the_whole_tiled_layout() {
        let window = json!({"layers": [
            {"kind": "tiled", "layout": {"split": {"split_id": "split:1"}}},
            {"kind": "floating", "layout": {"block_id": "block:f"}},
        ]});
        assert_eq!(anchor(&window, "block:c"), "split:1");
        let single = json!({"layers": [{"kind": "tiled", "layout": {"block_id": "block:c"}}]});
        assert_eq!(anchor(&single, "block:x"), "block:c");
    }

    #[test]
    fn files_split_script_uses_fs_browser_and_detects_older_rex() {
        let script = files_split_script("split:1", "/Users/me/repo with spaces");
        assert!(script.contains("com.superlogical.fs.browser"));
        assert!(script.contains("working_dir = d.dir"));
        assert!(script.contains("/Users/me/repo with spaces"));
        assert!(is_unsupported_files_error(
            "unknown flavor com.superlogical.fs.browser"
        ));
        assert!(is_unsupported_files_error("no creator for flavor"));
        assert!(!is_unsupported_files_error("working_dir does not exist"));
    }
}
