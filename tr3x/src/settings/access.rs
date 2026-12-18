use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use t3client::auth::{self, Cli, SETTINGS_WRITE};
use t3client::descriptor::{self, Local};
use t3client::env::Env;
use t3client::http::Api;
use t3client::rpc::RpcClient;
use t3client::store::Credential;

use crate::{state, t3};

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Access {
    Status,
    Enable,
    Revoke,
}

#[derive(Serialize, Deserialize)]
struct Grant {
    environment: String,
    label: String,
    credential: Credential,
}

impl Grant {
    fn path() -> PathBuf {
        state::dir().join("settings-access.json")
    }

    fn load() -> Result<Option<Self>> {
        let path = Self::path();
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
            Ok(m) => ensure!(
                m.is_file() && m.nlink() == 1 && m.mode() & 0o077 == 0,
                "Expected a private file at {}",
                path.display()
            ),
        }
        let grant: Self =
            serde_json::from_slice(&fs::read(&path)?).context("Invalid settings connection")?;
        ensure!(
            grant.credential.scopes == [SETTINGS_WRITE],
            "Unexpected permissions on the settings connection"
        );
        ensure!(
            grant
                .label
                .strip_prefix(&format!("{} settings · ", super::product()))
                .is_some_and(
                    |suffix| suffix.len() == 12 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
                ),
            "Unexpected settings session label"
        );
        Ok(Some(grant))
    }

    fn valid_for(&self, client: &Env) -> bool {
        client.is_local()
            && self.environment == client.id()
            && !self.credential.expired(t3::now_ms())
    }

    fn store(&self) -> Result<()> {
        ensure!(
            self.credential.scopes == [SETTINGS_WRITE],
            "T3 did not grant settings-only access"
        );
        let mut file = tempfile::NamedTempFile::new_in(state::dir())?;
        serde_json::to_writer(&mut file, self)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(Self::path())?;
        Ok(())
    }
}

pub(super) fn enable_hint() -> &'static str {
    if state::preview() {
        "On the host run tr3x-preview settings-access enable"
    } else {
        "On the host run tr3x settings-access enable"
    }
}

pub(super) fn writable(client: &Env) -> bool {
    client.holds(SETTINGS_WRITE)
        || (client.is_local()
            && Grant::load()
                .ok()
                .flatten()
                .is_some_and(|g| g.valid_for(client)))
}

async fn local_server(client: &Env) -> Result<Local> {
    let local = Local::read();
    ensure!(
        client.is_local() && local.environment_id.as_deref() == Some(client.id()),
        "Settings access is only available for this host's T3 server"
    );
    let origin = local.origin_or_default();
    ensure!(
        origin
            .strip_prefix("http://")
            .and_then(|s| s.parse::<SocketAddr>().ok())
            .is_some_and(|a| a.ip().is_loopback()),
        "Expected a loopback T3 server"
    );
    let descriptor = descriptor::fetch(&origin).await?;
    descriptor.require_environment(client.id())?;
    descriptor.require_supported_protocol()?;
    Ok(local)
}

pub async fn manage(action: Access) -> Result<()> {
    let client = t3::hub()
        .home()
        .context("This host has no T3 Code environment")?;
    if matches!(action, Access::Status) {
        let grant = Grant::load()?;
        let status = if grant.is_some_and(|g| g.valid_for(&client)) {
            "Settings connection enabled"
        } else if client.holds(SETTINGS_WRITE) {
            "The existing connection includes settings access"
        } else {
            "Shared T3 settings are read only"
        };
        println!("{status}");
        return Ok(());
    }
    let dir = state::dir();
    fs::create_dir_all(&dir)?;
    ensure!(
        fs::symlink_metadata(&dir)?.is_dir(),
        "Expected an unlinked state directory"
    );
    let lock = fs::File::open(dir)?;
    lock.try_lock()
        .context("Another settings operation is in progress")?;
    if let Some(grant) = Grant::load()? {
        ensure!(
            grant.environment == client.id(),
            "The settings connection belongs to another T3 environment"
        );
        if !grant.credential.expired(t3::now_ms()) {
            if matches!(action, Access::Enable) {
                println!("Settings connection already enabled");
                return Ok(());
            }
            let local = local_server(&client).await?;
            ensure!(
                auth::revoke_named(Cli::Local(&local), &grant.label, &grant.credential).await?,
                "Could not identify the settings connection in T3"
            );
        }
        fs::remove_file(Grant::path())?;
    }
    if matches!(action, Access::Revoke) {
        println!("Separate settings connection removed");
        return Ok(());
    }
    if client.holds(SETTINGS_WRITE) {
        println!("The existing connection includes settings access");
        return Ok(());
    }
    let local = local_server(&client).await?;
    let label = format!(
        "{} settings · {}",
        super::product(),
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    );
    let credential = auth::pair_settings(&local, &label).await?;
    let grant = Grant {
        environment: client.id().to_owned(),
        label,
        credential,
    };
    if let Err(error) = grant.store() {
        if !matches!(
            auth::revoke_named(Cli::Local(&local), &grant.label, &grant.credential).await,
            Ok(true)
        ) {
            return Err(error.context(format!("Revoke {} in T3 Code", grant.label)));
        }
        return Err(error);
    }
    println!(
        "Settings connection enabled for {} on this host",
        super::product()
    );
    Ok(())
}

pub(super) async fn save(client: &Env, key: &str, before: &Value, next: &Value) -> Result<()> {
    let actual = client.call("server.getSettings", json!({})).await?;
    ensure!(actual.get(key) == Some(before), super::STALE);
    let payload = json!({"patch": {(key): next}});
    let result = if client.holds(SETTINGS_WRITE) {
        client.call("server.updateSettings", payload).await?
    } else {
        let grant = Grant::load()?
            .filter(|g| g.valid_for(client))
            .context("Settings access expired")?;
        let local = local_server(client).await?;
        let api = Api::new(&local.origin_or_default(), &grant.credential.token);
        let rpc = RpcClient::connect(&api).await?;
        let result = rpc
            .call("server.updateSettings", payload, Duration::from_secs(15))
            .await;
        rpc.close();
        result?
    };
    ensure!(
        result.get(key) == Some(next),
        "T3 did not confirm this setting. Reopen Settings to check it."
    );
    Ok(())
}
