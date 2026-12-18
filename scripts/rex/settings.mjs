import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";

export function checkPrompt({ prompt }) {
  if (prompt.title === "Prompt suggestions" && prompt.items.some(row => row.title === "Off")) {
    assert(prompt.placeholder.includes("Review"));
    assert.equal(prompt.items.filter(row => row.detail === "Current").length, 1);
    assert(prompt.items.every(row => row.subtitle === undefined));
  }
  if (prompt.title === "Connections") {
    const current = prompt.items.find(row => row.title === "Studio");
    assert.equal(current.detail, "Current");
    assert.equal(current.subtitle, undefined);
  }
}

const title = name => name[0].toUpperCase() + name.slice(1);

export async function shortcut({ key, chat, pick, installation }) {
  key(chat, "ctrl+,");
  await pick("Connections", false, installation ? "Settings · " + title(installation) : "Settings");
}

export async function native({ installation, home, action, pick, response, submit, chat, until, prompts, config, responses, changes, layers, has }) {
  const name = installation ? "TR3X " + title(installation) : "TR3X";
  const path = home + "/config/" + (installation ? "tr3x-" + installation : "tr3x") + "/settings.json";
  const open = action(has("controls") ? "controls" : "settings");
  if (has("controls")) await pick("Settings…");
  await pick("Thread");
  await pick("Access", false);
  await response(open);
  submit(chat, "/settings");
  await pick("Connections");
  await pick("Studio", false);
  const display = action("settings");
  await pick(name);
  await pick("Chat width");
  await pick("Wide");
  await pick("Done");
  await response(display);
  assert.equal(JSON.parse(readFileSync(path)).chatWidth, "wide");
  if (installation) {
    const readOnly = action("settings");
    await pick("T3 Code");
    await pick("Prompt suggestions");
    await pick("Shared settings require access", false);
    await response(readOnly);
    const manual = action("settings");
    await pick(name);
    await pick("TR3X updates");
    await until(() => prompts.length, () => "Missing update command");
    const update = prompts[0].prompt.items.find(item => item.title === "Update on the Rex host");
    assert.equal(update?.subtitle, `tr3x install --name ${installation}`);
    await pick("Update on the Rex host", false);
    await response(manual);
    return;
  }
  const startChange = async () => {
    const id = action("settings");
    await pick("T3 Code");
    await pick("Prompt suggestions");
    await pick("Off");
    await until(() => prompts.length, () => "Missing confirmation");
    assert.deepEqual(prompts[0].prompt.items.map(i => i.title), ["Cancel", "Apply to Studio"]);
    assert.equal(prompts[0].prompt.placeholder, "Affects everyone using this T3 server");
    assert.equal(prompts[0].prompt.items[0].subtitle, undefined);
    assert.equal(prompts[0].prompt.items[1].subtitle, "On → Off");
    return id;
  };
  const cancel = await startChange();
  await pick("Cancel");
  await pick("Prompt suggestions", false);
  await response(cancel);
  const stale = await startChange();
  config.settings.promptSuggestionsEnabled = false;
  await pick("Apply to Studio");
  const rejected = await until(() => responses.get(stale), () => "No response to stale Settings");
  assert.match(rejected.error?.message, /settings changed/i);
  assert.deepEqual(changes, []);
  config.settings.promptSuggestionsEnabled = true;
  const apply = await startChange();
  await pick("Apply to Studio");
  await pick("Done");
  await response(apply);
  assert.deepEqual(changes, [{ patch: { promptSuggestionsEnabled: false } }]);
  assert.equal(config.settings.privateField, "never-in-a-picker");
  assert.equal(layers().length, 1);
  console.log("Native Settings showed scopes, rejected stale values and sent only the confirmed T3 field");
}

export async function multiple({ response, action, until, layers, block_id, session_id, shows, key, prompts }) {
  await response(action("settings"));
  const settings = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing private settings layer");
  const local = { session: session_id, block: settings.block_id };
  await shows(local, "Connections");
  key(local, "esc");
  await until(() => layers().length === 1, () => "Settings layer still open");
  assert.deepEqual(prompts, []);
}

export async function terminal({ slash, shows, key, layers, until, home }) {
  const settings = await slash("/settings");
  await shows(settings, "Connections");
  key(settings, ..."tr3x", "enter");
  await shows(settings, "Status line");
  key(settings, ..."status", "enter");
  await shows(settings, "Current");
  key(settings, "enter");
  await shows(settings, "Saved in TR3X");
  key(settings, "enter");
  await until(() => layers().length === 1, () => "Settings panel still open");
  assert.deepEqual(JSON.parse(readFileSync(home + "/config/tr3x/settings.json")), { chatWidth: "wide", statusLine: "on" });
  console.log("The Settings panel wrote local display preferences without changing T3");
}

export async function after(ctx) {
  const { home, server, binary, env, changes, exchange, unexpected, has } = ctx;
  const dir = home + "/host";
  const named = has("install");
  const state = named ? dir + ".review" : dir;
  const exe = named ? home + "/.local/bin/tr3x-review" : binary;
  if (named) copyFileSync(binary, exe);
  const data = home + "/t3/userdata";
  mkdirSync(dir);
  mkdirSync(data, { recursive: true });
  writeFileSync(data + "/environment-id", "studio");
  writeFileSync(data + "/server-runtime.json", JSON.stringify({ version: 1, origin: server.url.origin }));
  writeFileSync(dir + "/envs.json", JSON.stringify({
    version: 1, home: "studio", machines: [{ id: "studio", label: "Studio", via: "local" }],
  }));
  const original = JSON.stringify({ version: 1, machines: { studio: {
    token: "fixture", issuedAt: Date.now(), expiresAt: Date.now() + 864000000,
    scopes: ["orchestration:read", "orchestration:operate"],
  } } });
  writeFileSync(dir + "/credentials.json", original, { mode: 0o600 });
  const t3 = home + "/test-t3";
  writeFileSync(t3, [
    "#!/bin/sh", "set -eu",
    'case "$1 $2 $3" in',
    '  "auth pairing create") printf "%s\\n" "$@" >> "$HOME/scopes"; echo \x27{"credential":"demo-code"}\x27 ;;',
    '  "auth session list") cat "$HOME/sessions" ;;',
    '  "auth session revoke") printf "%s\\n" "$4" >> "$HOME/revoked" ;;',
    '  *) exit 1 ;;', 'esac', "",
  ].join("\n"), { mode: 0o700 });
  async function command(...args) {
    const proc = Bun.spawn([exe, ...args], {
      cwd: home, stdout: "pipe", stderr: "pipe", timeout: 12000,
      env: { ...env, TR3X_STATE_DIR: dir, TR3X_T3_COMMAND: t3 },
    });
    const [code, out, err] = await Promise.all([proc.exited, proc.stdout.text(), proc.stderr.text()]);
    assert(!out.includes("settings-fixture") && !err.includes("settings-fixture"));
    assert.equal(code, 0, err);
    return out;
  }
  const before = changes.length;
  const file = state + "/settings-access.json";
  assert.match(await command("settings-access"), /read only/);
  assert(!existsSync(file));
  writeFileSync(data + "/environment-id", "other");
  await assert.rejects(command("settings-access", "enable"), /only available/);
  assert(!existsSync(home + "/scopes"));
  writeFileSync(data + "/environment-id", "studio");
  await command("settings-access", "enable");
  await command("settings-access", "enable");
  assert.equal(changes.length, before);
  assert.deepEqual(readFileSync(home + "/scopes", "utf8").trim().split("\n").slice(8), ["--scope", "settings:write"]);
  const grant = JSON.parse(readFileSync(file));
  assert.deepEqual(grant.credential.scopes, ["settings:write"]);
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.equal(exchange.length, 1);
  assert.equal(exchange[0].scope, "settings:write");
  assert.equal(exchange[0].client_label, grant.label);
  assert.equal(exchange[0].subject_token, "demo-code");
  const panel = (...args) => command("panel", "settings", "--thread", "studio/coast", ...args).then(JSON.parse);
  let page = await panel("--items");
  for (const title of ["T3 Code", "Check for provider updates", "Off", "Apply to Studio"]) {
    const item = page.items.find(row => row.title === title);
    assert(item, "Missing " + title);
    page = await panel("--choice", item.id);
  }
  assert.equal(page.title, "Saved on Studio");
  assert.equal(ctx.tickets(), 1);
  assert.deepEqual(changes.slice(before), [{ patch: { enableProviderUpdateChecks: false } }]);
  const expiresAt = new Date(grant.credential.expiresAt).toISOString();
  writeFileSync(home + "/sessions", JSON.stringify([
    { sessionId: "original", client: { label: "Existing" }, expiresAt },
    { sessionId: "settings", client: { label: grant.label }, expiresAt },
  ]));
  writeFileSync(file, JSON.stringify({ ...grant, label: "Existing" }));
  await assert.rejects(command("settings-access", "revoke"), /Unexpected settings session label/);
  assert(!existsSync(home + "/revoked"));
  writeFileSync(file, JSON.stringify(grant));
  await command("settings-access", "revoke");
  assert.equal(readFileSync(home + "/revoked", "utf8"), "settings\n");
  assert(!existsSync(file));
  assert.match(await command("settings-access"), /read only/);
  assert.equal(readFileSync(dir + "/credentials.json", "utf8"), original);
  assert.deepEqual(unexpected, []);
  console.log("A separate local grant wrote one T3 setting and revoked only its own session");
}
