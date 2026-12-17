use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use pulldown_cmark::{Event, Tag};
use t3client::env::Env;
use t3client::projection::ThreadState;

use crate::chat::{GREEN, RESET, fit, one_line};
use crate::panel;
use crate::picker::{Item, Menu};
use crate::render::{code_source, markdown_events};
use crate::term::out;

#[derive(Hash)]
struct Source {
    section: &'static str,
    label: String,
    text: String,
}

impl Source {
    fn item(&self, index: usize) -> Item {
        let mut row = Item::new(index.to_string(), self.label.clone());
        row.section = Some(self.section.into());
        let first = self
            .text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        row.detail = fit(&one_line(first), 120);
        row
    }
}

fn sources(state: &ThreadState) -> Vec<Source> {
    let mut code = Vec::new();
    let mut messages = Vec::new();
    let mut commands = Vec::new();
    for item in state.items().into_iter().rev() {
        if item["streaming"] == true {
            continue;
        }
        let label = match item["type"].as_str() {
            Some("command_execution") => {
                if let Some(input) = item["input"].as_str().filter(|s| !s.is_empty()) {
                    commands.push(Source {
                        section: "Commands",
                        label: "Command".into(),
                        text: input.to_string(),
                    });
                }
                continue;
            }
            Some("user_message") => "You",
            Some("assistant_message") => "Assistant",
            _ => continue,
        };
        let Some(text) = item["text"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let mut events = markdown_events(text);
        while let Some(event) = events.next() {
            if let Event::Start(Tag::CodeBlock(kind)) = event {
                let (lang, body) = code_source(kind, &mut events);
                if !body.is_empty() {
                    let count = body.lines().count();
                    let unit = if count == 1 { "line" } else { "lines" };
                    let lang = lang.as_deref().unwrap_or("Code");
                    code.push(Source {
                        section: "Code blocks",
                        label: format!("{} · {count} {unit}", fit(lang, 20)),
                        text: body,
                    });
                }
            }
        }
        messages.push(Source {
            section: "Messages · Markdown",
            label: label.into(),
            text: text.to_string(),
        });
    }
    code.extend(messages);
    code.extend(commands);
    code
}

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

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let mut choices = sources(state);
    let link = choices.len();
    let mut rows: Vec<_> = choices.iter().enumerate().map(|(i, s)| s.item(i)).collect();
    let mut reference = Item::new(link.to_string(), "Copy thread link");
    reference.section = Some("Thread".into());
    rows.push(reference);
    let title = state.thread()["title"].as_str().unwrap_or_default();
    let mut menu = Menu::new(rows, None);
    if let Some(index) = selection
        .select("Copy from thread", &[title], &mut menu, "Copy", |i| {
            (client.id(), state.thread_id(), choices.get(i))
        })
        .await?
    {
        let text = if index == link {
            let config = client.server_config().await.ok();
            crate::link::thread(config.as_ref(), client.id(), state.thread_id())
        } else {
            choices.swap_remove(index).text
        };
        send(&text).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_source_before_wrapping_highlighting_or_trimming() {
        let body = "fn test() {\n\tprintln!(\"✓\");  \n}\n\n";
        let markdown = format!("First\n~~~~rust\n{body}~~~~\n\n    echo second\n");
        let thread = ThreadState::from_snapshot(&json!({"projection":{
            "thread":{"id":"t"},
            "turnItems":[
                {"type":"command_execution","input":"echo one\necho two","output":"result"},
                {"type":"user_message","text":"inline `x`"},
                {"type":"assistant_message","text":markdown},
                {"type":"assistant_message","streaming":true,"text":"incomplete"},
                {"type":"reasoning","text":"internal"}
            ]
        }}))
        .unwrap();
        let list = sources(&thread);
        assert_eq!(list.len(), 5);
        assert_eq!(list[0].text, body);
        assert_eq!(list[1].text, "echo second\n");
        assert_eq!(list[2].text, markdown);
        assert_eq!(list[3].text, "inline `x`");
        assert_eq!(list[4].text, "echo one\necho two");
        let osc = sequence(body).unwrap();
        assert_eq!(
            STANDARD
                .decode(
                    osc.strip_prefix("\x1b]52;c;")
                        .unwrap()
                        .strip_suffix('\x07')
                        .unwrap()
                )
                .unwrap(),
            body.as_bytes()
        );
    }

    #[test]
    fn untrusted_text_cannot_issue_terminal_commands() {
        let payload = "hello\x1b]52;c;AA\x07world";
        let choice = Source {
            section: "Commands",
            label: "Command".into(),
            text: payload.into(),
        };
        assert!(!choice.item(0).detail.contains(char::is_control));
        assert_eq!(sequence(payload).unwrap().matches('\x1b').count(), 1);
        assert!(sequence("").is_err());
        assert!(sequence(&"x".repeat(1024 * 1024 + 1)).is_err());
    }

    #[test]
    fn only_the_bare_command_opens_the_picker() {
        assert!(crate::actions::handles("copy"));
        assert!(!crate::actions::handles("copy a.txt b.txt"));
        assert!(!crate::actions::handles("copy/log"));
    }
}
