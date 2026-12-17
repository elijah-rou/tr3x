use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::signal::unix::{SignalKind, signal};

use crate::agents::Board;
use crate::{browse, inspect, t3};

struct Page(TempDir);

fn script(data: &Value) -> Result<String> {
    let encoded = serde_json::to_string(data)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(format!("window.showSnapshot({encoded});"))
}

impl Page {
    fn new(data: &Value) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("tr3x-view-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir()?;
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let html = include_str!("visual/index.html").replace("{{nonce}}", &nonce);
        fs::write(dir.path().join("index.html"), html)?;
        let page = Self(dir);
        page.update(data)?;
        Ok(page)
    }

    fn write(&self, file: &str, script: String) -> Result<()> {
        let tmp = self.0.path().join("next.js");
        fs::write(&tmp, script)?;
        fs::rename(tmp, self.0.path().join(file))?;
        Ok(())
    }

    fn update(&self, data: &Value) -> Result<()> {
        self.write("data.js", script(data)?)
    }

    fn resize(&self) -> Result<()> {
        let pixels = crossterm::terminal::window_size()
            .ok()
            .filter(|size| size.columns > 0)
            .map(|size| f64::from(size.width) / f64::from(size.columns))
            .unwrap_or_default();
        self.write("size.js", format!("window.setCellWidth({pixels});"))
    }

    async fn open(&self, program: &Path) -> Result<()> {
        let mut hangup = signal(SignalKind::hangup())?;
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut resize = signal(SignalKind::window_change())?;
        self.resize()?;
        let mut browser = Command::new(program)
            .arg("open")
            .arg(self.0.path().join("index.html"))
            .env("DO_NOT_TRACK", "1")
            .kill_on_drop(true)
            .spawn()
            .context("Could not start terminal-browser")?;
        loop {
            tokio::select! {
                status = browser.wait() => {
                    let status = status?;
                    ensure!(status.success(), "terminal-browser exited with {status}");
                    return Ok(());
                }
                _ = resize.recv() => self.resize()?,
                _ = hangup.recv() => break,
                _ = terminate.recv() => break,
                _ = interrupt.recv() => break,
            }
        }
        browser.kill().await?;
        Ok(())
    }
}

pub async fn dashboard() -> Result<()> {
    let Some(program) = browse::program() else {
        crate::term::out("\r\n  Visual view needs terminal-browser. Opening the text dashboard…");
        tokio::time::sleep(Duration::from_millis(1000)).await;
        let _scheme = crate::scheme::listen();
        return crate::agents::choose().await;
    };
    let hub = t3::hub();
    ensure!(!hub.envs().is_empty(), "Pair a machine to see its threads");
    let mut events = hub.watch_shells();
    let mut board = Board::default();
    let page = Page::new(&board.snapshot(&hub))?;
    let browser = page.open(&program);
    tokio::pin!(browser);
    let mut refresh = tokio::time::interval(Duration::from_millis(150));
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut changed = false;
    loop {
        tokio::select! {
            result = &mut browser => return result,
            Some((id, event)) = events.recv() => {
                board.apply(id, event);
                changed = true;
            }
            _ = refresh.tick(), if changed => {
                page.update(&board.snapshot(&hub))?;
                changed = false;
            }
        }
    }
}

pub async fn turn(key: &str, n: u64) -> Result<()> {
    let program = browse::program().context("Install terminal-browser to view a graphical diff")?;
    let (client, thread) = t3::thread(key)?;
    let diff = inspect::turn_diff(&client, &thread.thread, n).await?;
    let page = Page::new(&json!({"turn":n, "patch":diff}))?;
    page.open(&program).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_is_private_updates_in_place_and_cleans_up() {
        let page = Page::new(&json!({"agents":[]})).unwrap();
        let path = page.0.path().to_owned();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let html = fs::read_to_string(path.join("index.html")).unwrap();
        assert!(!html.contains("{{nonce}}"));
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("innerHTML"));
        page.update(&json!({"patch":"</script><b>&\u{2028}","turn":1}))
            .unwrap();
        let body = fs::read_to_string(path.join("data.js")).unwrap();
        assert!(!body.contains(['<', '>', '&', '\u{2028}']));
        assert!(body.contains("\\u003c/script\\u003e"));
        assert!(!path.join("next.js").exists());
        drop(page);
        assert!(!path.exists());
    }
}
