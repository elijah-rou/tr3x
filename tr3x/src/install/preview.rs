use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use crate::rex::Rex;
use crate::state::{self, State};
use crate::sync::{self, PREVIEW_LABEL};

const LOAD: &str = "\nrequire(\"tr3x_preview\")\n";

struct FileChange {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
    mode: u32,
}

fn ensure_regular(path: &Path) -> Result<Option<u32>> {
    match path.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_file() && meta.nlink() == 1,
                "Refusing to replace {}",
                path.display()
            );
            Ok(Some(meta.permissions().mode() & 0o777))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl FileChange {
    fn read(path: PathBuf, mode: u32) -> Result<Self> {
        let (before, mode) = match ensure_regular(&path)? {
            Some(mode) => (Some(fs::read(&path)?), mode),
            None => (None, mode),
        };
        Ok(Self {
            path,
            before,
            after: None,
            mode,
        })
    }

    fn apply(&self, rollback: bool) -> Result<()> {
        let (old, new) = if rollback {
            (&self.after, &self.before)
        } else {
            (&self.before, &self.after)
        };
        if old == new {
            return Ok(());
        }
        let path = &self.path;
        ensure!(
            &Self::read(path.clone(), self.mode)?.before == old,
            "{} changed during install",
            path.display()
        );
        if let Some(bytes) = new {
            let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            tmp.write_all(bytes)?;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(self.mode))?;
            tmp.as_file().sync_all()?;
            if old.is_some() {
                tmp.persist(path)?;
            } else {
                tmp.persist_noclobber(path)?;
            }
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

fn directory(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_absolute() && dir.file_name().is_some(),
        "Expected an absolute path: {}",
        dir.display()
    );
    fs::create_dir_all(dir)?;
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "Refusing linked directory {}",
        dir.display()
    );
    Ok(())
}

async fn keymap(rex: &Rex) -> Result<Value> {
    let map: Value = serde_json::from_str(&rex.run(&["keymap", "--json"], None).await?)?;
    let live = Path::new(
        map["config"]["path"]
            .as_str()
            .context("Rex did not report its config path")?,
    );
    ensure!(
        live == super::config_dir().join("init.lua"),
        "Rex is using a different config: {}",
        live.display()
    );
    ensure!(
        map["diagnostics"].as_array().is_none_or(Vec::is_empty),
        "Rex configuration has diagnostics: {}",
        map["diagnostics"]
    );
    ensure!(map["actions"].is_array(), "Rex did not report its actions");
    Ok(map)
}

fn other_actions(map: &Value) -> std::collections::BTreeMap<&str, &Value> {
    map["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|action| {
            let name = action["name"].as_str()?;
            (!name.starts_with("t3_preview_")).then_some((name, action))
        })
        .collect()
}

fn registered(map: &Value) -> bool {
    map["actions"].as_array().unwrap().iter().any(|a| {
        a["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("t3_preview_"))
    })
}

async fn sessions(rex: &Rex) -> Result<Vec<String>> {
    let live = rex.sessions().await?;
    let ids = State::load().sessions();
    let mut owned = Vec::new();
    for row in live {
        let Some(id) = row["session_id"].as_str() else {
            continue;
        };
        if ids.iter().any(|known| known == id) {
            let label = row["label"].as_str().unwrap_or_default();
            ensure!(
                label == PREVIEW_LABEL || label.starts_with(&format!("{PREVIEW_LABEL} · ")),
                "Preview session has a different label. Check it in Rex before continuing."
            );
            owned.push(id.to_string());
        }
    }
    Ok(owned)
}

async fn stop() -> Result<()> {
    sync::stop().await;
    ensure!(sync::running().is_none(), "Preview sync is still running");
    Ok(())
}

async fn check(rex: &Rex) -> Result<()> {
    let map = keymap(rex).await?;
    let actions = map["actions"].as_array().unwrap();
    let panels = crate::actions::ALL
        .iter()
        .filter(|action| matches!(action.args, ["panel", _]))
        .map(|action| action.id);
    for id in std::iter::once("t3_inbox").chain(panels) {
        let name = format!("t3_preview_{}", id.trim_start_matches("t3_"));
        ensure!(
            actions.iter().any(|action| action["name"] == name),
            "Rex has not loaded {name}"
        );
    }
    ensure!(sync::running().is_some(), "Preview sync is not running");
    let ids = sessions(rex).await?;
    ensure!(!ids.is_empty(), "No Preview session in Rex");
    println!(
        "{PREVIEW_LABEL} · {} session(s), {} thread tab(s). Preview updates are manual.",
        ids.len(),
        State::load().window_count()
    );
    Ok(())
}

pub async fn doctor() -> Result<()> {
    check(&Rex::find()).await
}

async fn reload(rex: &Rex, before: &Value, install: bool) -> Result<()> {
    super::reload(rex).await.map_err(anyhow::Error::msg)?;
    let after = keymap(rex).await?;
    ensure!(
        before["bindings"] == after["bindings"],
        "Rex shortcuts changed"
    );
    ensure!(
        other_actions(before) == other_actions(&after),
        "Other Rex actions changed"
    );
    ensure!(
        registered(&after) == install,
        "Rex did not {} Preview actions",
        if install { "load" } else { "remove" }
    );
    if install {
        for _ in 0..80 {
            if sync::running().is_some() && !sessions(rex).await?.is_empty() {
                return check(rex).await;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        bail!(
            "Preview sync did not start. Check {}",
            sync::log_path().display()
        );
    }
    stop().await?;
    for id in sessions(rex).await? {
        rex.run(&["kill", &id], None).await?;
    }
    Ok(())
}

async fn change(install: bool) -> Result<()> {
    ensure!(
        state::preview() && state::dir() != state::connections(),
        "Preview needs separate state"
    );
    let rex = Rex::find();
    let config = super::config_dir();
    let bin = super::home().join(".local/bin/tr3x-preview");
    let dir = state::dir();
    for path in [&config, bin.parent().unwrap(), &dir] {
        directory(path)?;
    }
    for name in ["state.json", "sync.lock", "sync.log"] {
        ensure_regular(&dir.join(name))?;
    }
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("install.lock"))?;
    lock.try_lock()
        .context("Another Preview install is in progress")?;
    let map = keymap(&rex).await?;
    let mut init = FileChange::read(config.join("init.lua"), 0o600)?;
    let mut module = FileChange::read(config.join("tr3x_preview.lua"), 0o600)?;
    let mut exe = FileChange::read(bin.clone(), 0o755)?;
    let text = std::str::from_utf8(init.before.as_deref().unwrap_or_default())?;
    let existing = text.contains(LOAD);
    if existing {
        ensure!(
            text.matches(LOAD).count() == 1,
            "More than one Preview registration in init.lua"
        );
        let content = std::str::from_utf8(
            module
                .before
                .as_deref()
                .context("Missing tr3x_preview.lua")?,
        )?;
        ensure!(
            content.lines().any(|s| s == "local PREVIEW = true")
                && content.lines().any(|s| s
                    == format!(
                        "local TR3X = {}",
                        crate::actions::quote(&bin.to_string_lossy())
                    )),
            "Unrecognized Preview module"
        );
    } else {
        ensure!(
            exe.before.is_none()
                && module.before.is_none()
                && !registered(&map)
                && !text.contains("tr3x_preview"),
            "Existing Preview files or actions are unmanaged. Nothing was replaced."
        );
        ensure!(
            sync::running().is_none(),
            "A different sync is already using the Preview state directory"
        );
        if !install {
            println!("Preview is already removed");
            return Ok(());
        }
    }
    let previous = sessions(&rex).await?;
    if install {
        ensure!(
            !crate::t3::hub().envs().is_empty(),
            "Connect TR3X to T3 Code before installing Preview"
        );
        init.after = Some(
            if existing {
                text.to_owned()
            } else {
                format!("{text}{LOAD}")
            }
            .into_bytes(),
        );
        module.after = Some(super::lua(&bin, &rex.bin).into_bytes());
        exe.after = Some(fs::read(std::env::current_exe()?)?);
    } else {
        init.after = Some(text.replacen(LOAD, "", 1).into_bytes());
    }
    let changes = if install {
        [exe, module, init]
    } else {
        [init, module, exe]
    };
    let mut written = 0;
    let result: Result<()> = async {
        for change in &changes {
            change
                .apply(false)
                .with_context(|| format!("Updating {}", change.path.display()))?;
            written += 1;
        }
        if install
            && existing
            && (changes[0].before != changes[0].after || changes[1].before != changes[1].after)
        {
            stop().await?;
        }
        reload(&rex, &map, install).await
    }
    .await;
    if let Err(error) = result {
        let restore: Result<()> = async {
            if written == changes.len() && install {
                stop().await?;
            }
            for change in changes[..written].iter().rev() {
                change.apply(true)?;
            }
            if written == changes.len() {
                super::reload(&rex).await.map_err(anyhow::Error::msg)?;
                if !existing {
                    for id in sessions(&rex).await? {
                        if !previous.contains(&id) {
                            rex.run(&["kill", &id], None).await?;
                        }
                    }
                }
            }
            Ok(())
        }
        .await;
        if let Err(why) = restore {
            return Err(error.context(format!("Could not fully restore Preview: {why:#}")));
        }
        return Err(error.context("Restored the previous files"));
    }
    if !install {
        println!("Removed Preview. Kept its settings, drafts and shared T3 connections.");
    }
    Ok(())
}

pub async fn install() -> Result<()> {
    change(true).await
}

pub async fn remove() -> Result<()> {
    change(false).await
}
