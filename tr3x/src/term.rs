//! The one way tr3x writes to its terminal: the whole string under one stdout lock, flushed
//! before returning, write errors ignored (a closed pane has nothing left to tell).

use std::io::Write;

pub async fn copy(text: &str) -> anyhow::Result<()> {
    use crate::chat::{GREEN, RESET};
    out(&clipboard_sequence(text)?);
    out(&format!("\r\n  {GREEN}✓ Sent to Rex clipboard{RESET}"));
    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
    Ok(())
}

pub fn out(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

pub fn clipboard_sequence(text: &str) -> anyhow::Result<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    anyhow::ensure!(!text.is_empty(), "Nothing to copy");
    anyhow::ensure!(
        text.len() <= 1024 * 1024,
        "Selection exceeds the 1 MiB copy limit"
    );
    Ok(format!("\x1b]52;c;{}\x07", STANDARD.encode(text)))
}
