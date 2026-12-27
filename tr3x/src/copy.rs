use crate::chat::{GREEN, RESET};
use crate::term::out;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};

pub fn sequence(text: &str) -> Result<String> {
    ensure!(!text.is_empty(), "Nothing to copy");
    ensure!(
        text.len() <= 1024 * 1024,
        "Selection exceeds the 1 MiB copy limit"
    );
    Ok(format!("\x1b]52;c;{}\x07", STANDARD.encode(text)))
}

pub async fn send(text: &str) -> Result<()> {
    out(&sequence(text)?);
    out(&format!("\r\n  {GREEN}✓ Sent to Rex clipboard{RESET}"));
    tokio::time::sleep(std::time::Duration::from_millis(650)).await;
    Ok(())
}
