#!/usr/bin/env bun
import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const bundled = ["Rex", "Rex Beta"].map(name =>
  "/Applications/" + name + ".app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex"
);
const rex = process.env.TR3X_REX || Bun.which("rex") || bundled.find(existsSync);
const binary = resolve(process.argv[2] || "target/release/tr3x");
assert(rex && existsSync(rex), "Set TR3X_REX to the Rex CLI path");
assert(existsSync(binary), "Build tr3x or pass a binary path");

const now = new Date().toISOString();
const code = "fn limit(n: u32) -> u32 {\n\tn.min(64)  \n}\n";
const diff = "diff --git a/lib.rs b/lib.rs\n--- a/lib.rs\n+++ b/lib.rs\n@@ -1 +1 @@\n-n\n+n.min(64)\n";
const thread = {
  id: "coast", projectId: "atlas", title: "Retry cap", branch: "feature",
  modelSelection: { instanceId: "codex", model: "test" },
  runtimeMode: "approval-required", interactionMode: "default",
  status: "completed", latestRunId: "r", createdAt: now, updatedAt: now,
  latestRunStartedAt: now, latestRunCompletedAt: now,
};
const shell = {
  snapshotSequence: 1, projects: [{ id: "atlas", title: "Atlas", workspaceRoot: "/demo" }],
  threads: [thread, { ...thread, id: "other", title: "Pick a color", pendingRuntimeRequest: { kind: "user_input" } }],
};
const snapshot = {
  snapshotSequence: 1,
  projection: {
    thread,
    runs: [{ id: "r", ordinal: 1, status: "completed", startedAt: now, completedAt: now }],
    turnItems: [{
      type: "assistant_message", id: "a", runId: "r", threadId: thread.id,
      status: "completed", ordinal: 1, updatedAt: now, text: "Bounded retries\n\n~~~rust\n" + code + "~~~",
    }],
    checkpoints: [{ threadId: thread.id, id: "check", runId: "r", status: "ready", appRunOrdinal: 1 }],
  },
};
const config = { providers: [{ instanceId: "codex", driver: "codex", status: "ready", models: [{ slug: "test" }] }] };
const commands = [];
const ranges = [];
const unexpected = [];

function fakeT3() {
  return Bun.serve({
    hostname: "127.0.0.1", port: 0,
    fetch(req, server) {
      if (server.upgrade(req)) return;
      const path = new URL(req.url).pathname;
      switch (path) {
        case "/.well-known/t3/environment":
          return Response.json({
            environmentId: "studio", label: "Studio", orchestrationProtocolVersion: 2,
            capabilities: { threadSettlement: true, threadSnooze: true }, serverVersion: "0.1.17",
          });
        case "/api/auth/websocket-ticket/rpc": return Response.json({ ticket: "fixture" });
        case "/api/orchestration/shell": return Response.json(shell);
        case "/api/orchestration/threads/coast/bounded": return Response.json(snapshot);
        default:
          unexpected.push(path);
          return new Response(null, { status: 404 });
      }
    },
    websocket: {
      message(socket, raw) {
        const { _tag, id: requestId, tag, payload } = JSON.parse(String(raw));
        if (_tag === "Ping") return socket.send(JSON.stringify({ _tag: "Pong" }));
        if (_tag !== "Request") return;
        const send = value => socket.send(JSON.stringify({ _tag: "Exit", requestId, exit: { _tag: "Success", value } }));
        const chunk = (...values) => socket.send(JSON.stringify({ _tag: "Chunk", requestId, values }));
        switch (tag) {
          case "orchestration.subscribeShell":
            return chunk({ kind: "snapshot", snapshot: shell }, { kind: "synchronized" });
          case "orchestration.subscribeThread":
            return chunk({ kind: "snapshot", ...snapshot }, { kind: "synchronized" });
          case "orchestration.subscribePromptSuggestion": return;
          case "server.refreshProviders":
          case "server.getConfig": return send(config);
          case "subscribeServerConfig": return chunk({ type: "snapshot", version: 1, config });
          case "orchestration.getTurnDiff":
            ranges.push(payload);
            return send({ ...payload, diff });
          case "orchestration.dispatchCommand":
            commands.push(payload);
            return send({ sequence: 2 });
          default:
            unexpected.push(tag);
            return send({});
        }
      },
    },
  });
}

const home = mkdtempSync("/tmp/tr3x-rex-");
const socket = "unix://" + home + "/rex.sock";
const env = {
  TR3X_REX: rex, REX_SERVER: socket, HOME: home, TMPDIR: home, PATH: home + ":/usr/bin:/bin",
  XDG_CONFIG_HOME: home + "/config", XDG_CACHE_HOME: home + "/cache", TR3X_STATE_DIR: home,
  T3CODE_HOME: home + "/t3", TR3X_WEB_URL: "none", TR3X_PASSIVE: "1", LANG: "en_US.UTF-8",
};
function run(...args) {
  const result = Bun.spawnSync([rex, "--autostart=false", "-S", socket, ...args], {
    env, cwd: home, timeout: 5000, stdout: "pipe", stderr: "pipe",
  });
  assert.equal(result.exitCode, 0, args[0] + " " + result.stderr);
  return result.stdout.toString();
}
async function until(condition, message) {
  const end = Date.now() + 8000;
  do {
    const value = condition();
    if (value) return value;
    await Bun.sleep(50);
  } while (Date.now() < end);
  throw new Error(message() + "\nUnexpected requests " + JSON.stringify(unexpected));
}
function open(...args) {
  const result = JSON.parse(run("new", "--json", "--shell=none", "--keep-open", "--", binary, ...args));
  return { session: result.session_id, block: result.initial_windows[0].block_ids[0] };
}
const panel = name => open("panel", name, "--thread", "studio/coast");
const key = (pane, ...keys) => run("send-key", "-b", pane.block, ...keys);
function shows(pane, text) {
  const screen = () => run("capture", "--trim", "-b", pane.block);
  return until(() => screen().includes(text), () => "Missing " + text + "\n" + screen());
}
function clipboard({ session, block }, expected) {
  const request = JSON.stringify({ block_id: block, args: {} });
  const data = () => JSON.parse(run("api", "call", "-s", session, "com.superlogical.terminal.clipboard_read", request)).data;
  return until(() => data() === expected, () => "Clipboard mismatch " + JSON.stringify(data()));
}

async function palette(chat, layers, preview = false) {
  const session_id = chat.session;
  const block_id = chat.block;
  const inspectWindow = () => JSON.parse(run("session", "inspect", session_id, "--json")).windows[0];
  const window = inspectWindow();
  if (!preview) writeFileSync(home + "/state.json", JSON.stringify({
    version: 2, groups: { "": { sessionId: session_id, windows: {
      "studio/coast": { windowId: window.window_id, label: thread.title },
    } } },
  }));
  const prefix = preview ? "t3_preview_" : "t3_";
  const prompts = [];
  const responses = new Map();
  const connected = new Set();
  function connect(name) {
    const socket = new WebSocket("ws+unix://" + home + "/rex.sock:/api/control", "rex.control.v1");
    socket.onopen = () => socket.send(JSON.stringify({
      type: "hello", api_revision: 44, client: { kind: "app", platform: "macos", name },
    }));
    socket.onmessage = ({ data }) => {
      const { type, payload, id, error } = JSON.parse(data);
      if (type === "welcome") connected.add(socket);
      if (type === "response") responses.set(id, { payload, error });
      if (type === "event" && payload.type === "client_prompt_requested") prompts.push(payload.payload);
    };
    return socket;
  }
  const app = connect("Rex exercise");
  let next = 0;
  function request(method, payload) {
    const id = String(++next);
    app.send(JSON.stringify({ type: "request", id, method, payload }));
    return id;
  }
  async function response(id) {
    const result = await until(() => responses.get(id), () => "Missing Rex reply " + id);
    assert(!result.error, JSON.stringify(result.error));
  }
  function action(name) {
    return request("client.action", { session_id, block_id, action: prefix + name, origin: "palette" });
  }
  async function pick(label, choose = true) {
    const { call_id, prompt } = await until(() => prompts.shift(), () => "Missing native picker for " + label);
    const item = prompt.items.find(row => row.title === label);
    assert(item, "Missing " + label + " in " + prompt.title);
    const result = choose ? { ids: [item.id] } : { cancelled: true };
    const answeredAt = performance.now();
    await response(request("client.reply", { call_id, result }));
    return answeredAt;
  }
  async function dismissCopyLayer() {
    const layer = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing copy layer");
    const local = { session: session_id, block: layer.block_id };
    await shows(local, "Code blocks");
    key(local, "esc");
    await until(() => layers().length === 1, () => "Copy layer still open");
    assert.deepEqual(prompts, []);
  }
  try {
    await until(() => connected.has(app), () => "Rex did not accept the test app");
    run("do", "-s", session_id, "-b", block_id, prefix + "copy");
    await dismissCopyLayer();
    await response(request("session.attach", { session_id }));
    const differentState = run("do", "-s", session_id, "-b", block_id, prefix + "copy",
      "--args", JSON.stringify({ tr3x_state: home + "/other" }), "--json");
    assert.deepEqual(JSON.parse(differentState), { handled: false });
    assert.equal(layers().length, 1);
    assert.deepEqual(prompts, []);
    const before = commands.length;
    key(chat, "ctrl+d");
    await pick("Settle thread", false);
    for (const [command, label] of [["/copy", "rust · 3 lines"], ["/controls", "Copy…"], ["/inspect", "Turn diff"]]) {
      run("send", "--submit", "-b", block_id, command);
      await pick(label, false);
    }
    assert.equal(layers().length, 1);
    if (preview) {
      const nested = action("controls");
      await pick("Copy…");
      await pick("rust · 3 lines", false);
      await response(nested);
      assert.equal(commands.length, before);
      console.log("Preview routed Reply and nested pickers to its own Rex actions");
      return;
    }
    assert.equal(commands.length, 0);
    console.log("Ctrl+D, /copy, /controls and /inspect opened Rex pickers directly from Reply");
    const fromTerminal = Bun.spawn([rex, "--autostart=false", "-S", socket,
      "do", "-s", session_id, "-b", block_id, "t3_controls"], {
      cwd: home, env, stdout: "ignore", stderr: "pipe",
    });
    try {
      await pick("Settle thread", false);
      assert.equal(await fromTerminal.exited, 0, await new Response(fromTerminal.stderr).text());
      assert.equal(layers().length, 1);
    } finally {
      if (fromTerminal.exitCode === null) fromTerminal.kill();
    }
    const inspect = action("inspect");
    await pick("Turn diff", false);
    await response(inspect);
    assert.equal(layers().length, 1);
    assert.deepEqual(ranges, []);
    run("send", "--submit", "-b", block_id, "/inspect");
    const answeredAt = await pick("Turn diff");
    const selected = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing selected patch");
    const patch = { session: session_id, block: selected.block_id };
    await response(request("session.own_block", { session_id, block_ids: [patch.block], mode: "take" }));
    const macRestoresReplyAt = answeredAt + 230;
    await Bun.sleep(Math.max(0, macRestoresReplyAt - performance.now()));
    await response(request("session.focus_block", { session_id, block_id }));
    await shows(patch, "+n.min(64)");
    await until(() => inspectWindow().focused_block_id === patch.block, () => "Picker left focus in Reply");
    await response(request("client.key", { session_id, key: { action: "press", key: "escape" } }));
    await until(() => layers().length === 1, () => "Native inspection did not return to chat");
    assert.equal(inspectWindow().focused_block_id, block_id);
    assert.deepEqual(ranges, [{ threadId: "coast", fromTurnCount: 0, toTurnCount: 1 }]);
    const copy = action("controls");
    await pick("Copy…");
    await pick("rust · 3 lines");
    await response(copy);
    const output = await until(() => layers().find(b => b.block_id !== block_id), () => "No copy receipt");
    const receipt = { session: session_id, block: output.block_id };
    await shows(receipt, "Sent to Rex clipboard");
    await clipboard(receipt, code);
    await until(() => layers().length === 1, () => "Copy receipt still open");
    const stale = action("controls");
    await until(() => prompts.length, () => "Missing controls before thread update");
    thread.activeRunId = "new-turn";
    await pick("Settle thread");
    const rejected = await until(() => responses.get(stale), () => "No response for a stale choice");
    assert.match(rejected.error?.message, /selection changed/i);
    assert.equal(commands.length, 0);
    delete thread.activeRunId;
    const settle = action("controls");
    await pick("Settle thread");
    await response(settle);
    assert.equal(commands.length, 1);
    assert.equal(commands[0].type, "thread.settle");
    assert.equal(commands[0].threadId, "coast");
    assert.equal(layers().length, 1);
    console.log("Rex showed pickers from the app and CLI, copied source and rejected stale Settle");
    const other = connect("Second device");
    try {
      await until(() => connected.has(other), () => "Rex did not accept the second app");
      await response(action("copy"));
      await dismissCopyLayer();
      run("send", "--submit", "-b", block_id, "/copy");
      await dismissCopyLayer();
      console.log("Unattached and multiple apps kept the picker over the thread without broadcasting");
    } finally {
      other.close();
    }
  } finally {
    app.close();
  }
}

async function exercise() {
  const chat = open("chat", "studio/coast", "--passive");
  await shows(chat, "Bounded retries");
  const layers = () => JSON.parse(run("block", "ls", "-s", chat.session, "--json")).blocks;
  async function slash(command) {
    run("send", "--submit", "-b", chat.block, command);
    const layer = await until(() => layers().find(b => b.block_id !== chat.block), () => "No layer for " + command);
    return { session: chat.session, block: layer.block_id };
  }
  await palette(chat, layers);
  const picker = await slash("/copy");
  await shows(picker, "Code blocks");
  key(picker, "esc");
  await until(() => layers().length === 1, () => "Copy layer still open");
  const source = panel("copy");
  await shows(source, "fn limit");
  key(source, "enter");
  await clipboard(source, code);
  console.log("Copy preserved tabs, spaces and the final newline");

  key(chat, "ctrl+d");
  const layer = await until(() => layers().find(b => b.block_id !== chat.block), () => "Ctrl+D did not open controls");
  const menu = { session: chat.session, block: layer.block_id };
  await shows(menu, "Settle thread");
  key(menu, ..."archive", "enter");
  await shows(menu, "Cancel");
  key(menu, "enter");
  await until(() => layers().length === 1, () => "Controls still open after cancelling");
  assert.equal(commands.length, 1);
  console.log("Ctrl+D opened controls and cancelling Archive left the thread alone");

  const controls = panel("controls");
  await shows(controls, "Settle thread");
  key(controls, ..."settle", "enter");
  await until(() => commands.length === 2, () => "No second settle command");
  assert.equal(commands[1].type, "thread.settle");
  assert.equal(commands[1].threadId, "coast");
  console.log("Settle targeted the focused thread");

  const inspect = panel("inspect");
  await shows(inspect, "Turn diff");
  key(inspect, "enter");
  await shows(inspect, "+n.min(64)");
  key(inspect, "c");
  await clipboard(inspect, diff);
  assert.deepEqual(ranges, [
    { threadId: "coast", fromTurnCount: 0, toTurnCount: 1 },
    { threadId: "coast", fromTurnCount: 0, toTurnCount: 1 },
  ]);
  console.log("Inspector copied the saved patch for the selected turn");

  const agents = panel("agents");
  await shows(agents, "1 needs you");
  key(agents, ..."color", "enter");
  await shows(agents, "Pick a color");
  await shows(agents, "Copy thread link");
  console.log("Agent dashboard found the thread awaiting input");

  const dashboard = await slash("/visual");
  const path = home + "/view";
  const view = await until(() => existsSync(path) && readFileSync(path, "utf8").trim(), () => "Missing browser view");
  const file = name => readFileSync(view + "/" + name, "utf8");
  await until(() => file("data.js").includes("Pick a color"), () => "Missing dashboard data");
  assert(file("index.html").includes("Agent activity"));
  for (const [columns, rows, cell_width_px, cell_height_px] of [[181, 40, 16, 39], [95, 31, 8, 16]]) {
    const args = { columns, rows, cell_width_px, cell_height_px };
    const request = JSON.stringify({ block_id: dashboard.block, args });
    run("api", "call", "-s", dashboard.session, "com.superlogical.terminal.resize", request);
    await until(() => file("size.js") === "window.setCellWidth(" + cell_width_px + ");",
      () => "Wrong terminal cell width " + file("size.js"));
  }
  key(dashboard, "enter");
  await until(() => layers().length === 1 && !existsSync(view), () => "Visual layer or files left open");
  assert.equal(commands.length, 2);
  assert.deepEqual(unexpected, []);
  console.log("Dashboard reported both display sizes to the browser stand-in and cleaned up");
}

async function sideBySide() {
  const stable = home + "/regular";
  const preview = stable + ".preview";
  const exe = home + "/.local/bin/tr3x-preview";
  const dir = home + "/config/rex";
  const config = dir + "/init.lua";
  const original = 'require("tr3x")\n';
  const local = { ...env, TR3X_STATE_DIR: stable };
  mkdirSync(stable);
  for (const name of ["envs.json", "credentials.json"]) {
    copyFileSync(home + "/" + name, stable + "/" + name);
  }
  shell.threads = [thread];
  shell.projects[0].workspaceRoot = home;
  async function cli(program, ...args) {
    const process = Bun.spawn([program, ...args], { cwd: home, env: local, stdout: "pipe", stderr: "pipe", timeout: 35000 });
    const [code, stdout, stderr] = await Promise.all([process.exited, process.stdout.text(), process.stderr.text()]);
    assert.equal(code, 0, args.join(" ") + "\n" + stdout + stderr);
    return stdout;
  }
  const map = () => JSON.parse(run("keymap", "--json"));
  const sessions = label => JSON.parse(run("ls", "--json")).sessions.filter(s => s.label === label).map(s => s.session_id);
  const group = path => JSON.parse(readFileSync(path + "/state.json", "utf8")).groups[""];
  const active = path => existsSync(path + "/state.json") && group(path)?.windows?.["studio/coast"];
  const init = await cli(binary, "lua");
  const ordinary = home + "/config/tr3x/settings.json";
  mkdirSync(home + "/config/tr3x");
  const settings = '{"updates":"off","chatWidth":"wide"}';
  writeFileSync(ordinary, settings);
  writeFileSync(dir + "/tr3x.lua", init);
  writeFileSync(config, original);
  const regular = Bun.spawn([binary, "sync", "--log", "--no-first"], { cwd: home, env: local, stdout: "ignore", stderr: "ignore" });
  let installed = false;
  try {
    const window = await until(() => active(stable), () => "Missing regular session");
    const id = group(stable).sessionId;
    run("config", "reload");
    const before = map();
    const credentials = readFileSync(stable + "/credentials.json");
    assert(before.actions.some(a => a.name === "t3_controls"));
    const module = dir + "/tr3x_preview.lua";
    symlinkSync(dir + "/tr3x.lua", module);
    await assert.rejects(cli(binary, "install", "--preview"), /Refusing to replace/);
    assert.equal(readFileSync(dir + "/tr3x.lua", "utf8"), init);
    rmSync(module);
    const failingRex = home + "/fail-reload";
    writeFileSync(failingRex, [
      "#!/bin/sh", "set -eu", 'if [ "$2" = config ] && [ "$3" = reload ] && [ -f "$HOME/fail-once" ]; then',
      '  rm "$HOME/fail-once"', '  echo "refused reload" >&2', "  exit 1", "fi", 'exec "$TEST_REX" "$@"', "",
    ].join("\n"), { mode: 0o700 });
    writeFileSync(home + "/fail-once", "");
    local.TEST_REX = rex;
    local.TR3X_REX = failingRex;
    await assert.rejects(cli(binary, "install", "--preview"), /refused reload/);
    assert.equal(readFileSync(config, "utf8"), original);
    assert(!existsSync(module) && !existsSync(exe));
    assert.deepEqual(map().actions, before.actions);
    assert.deepEqual(sessions("T3 Code"), [id]);
    local.TR3X_REX = rex;
    console.log("Preview refused a linked file and restored the original installation after a failed reload");
    await cli(binary, "install", "--preview");
    installed = true;
    const testWindow = await until(() => active(preview), () => "Missing preview thread");
    const testId = group(preview).sessionId;
    assert.notEqual(id, testId);
    assert.notEqual(window.windowId, testWindow.windowId);
    const checkSessions = () => {
      assert.deepEqual(sessions("T3 Code"), [id]);
      assert.deepEqual(sessions("T3 Code · Preview"), [testId]);
      assert.equal(group(stable).windows["studio/coast"].windowId, window.windowId);
    };
    checkSessions();
    const after = map();
    assert.deepEqual(after.bindings, before.bindings);
    assert.deepEqual(after.actions.filter(a => !a.name.startsWith("t3_preview_")), before.actions);
    assert(after.actions.some(a => a.name === "t3_preview_controls"));
    assert(!after.actions.some(a => a.name === "t3_preview_update"));
    assert(!existsSync(preview + "/credentials.json"));
    await cli(exe, "width", "full");
    assert.equal(JSON.parse(readFileSync(home + "/config/tr3x-preview/settings.json")).chatWidth, "full");
    assert.match(await cli(exe, "updates"), /manual/i);
    assert.match(await cli(exe, "doctor"), /Preview/);
    assert.equal(readFileSync(ordinary, "utf8"), settings);
    run("config", "reload");
    await cli(binary, "install", "--preview");
    checkSessions();
    const view = JSON.parse(run("session", "inspect", testId, "--json"));
    const layer = view.windows.find(w => w.window_id === testWindow.windowId).layers[0];
    const chat = { session: testId, block: layer.blocks[0].block_id };
    await shows(chat, "Bounded retries");
    const layers = () => JSON.parse(run("block", "ls", "-s", testId, "--json")).blocks;
    await palette(chat, layers, true);
    run("send", "--submit", "-b", chat.block, "/controls");
    const panel = await until(() => layers().find(b => b.block_id !== chat.block), () => "Missing Preview controls");
    await shows({block: panel.block_id}, "Settle thread");
    key({block: panel.block_id}, "esc");
    const count = commands.length;
    run("window", "close", "-s", testId, testWindow.windowId);
    await until(() => group(preview).dismissed?.["studio/coast"], () => "Preview did not hide the closed tab");
    assert.equal(commands.length, count);
    checkSessions();
    await cli(exe, "uninstall");
    installed = false;
    assert.deepEqual(sessions("T3 Code · Preview"), []);
    assert.deepEqual(sessions("T3 Code"), [id]);
    assert.equal(commands.length, count);
    assert.equal(readFileSync(config, "utf8"), original);
    assert.equal(readFileSync(dir + "/tr3x.lua", "utf8"), init);
    assert.deepEqual(readFileSync(stable + "/credentials.json"), credentials);
    assert.deepEqual(map().actions, before.actions);
    assert.deepEqual(map().bindings, before.bindings);
    assert(!existsSync(dir + "/tr3x_preview.lua") && !existsSync(exe));
    assert.equal(regular.exitCode, null);
    console.log("Preview loaded beside TR3X, survived reload and left shortcuts, settings, credentials and threads intact");
  } finally {
    if (installed) await cli(exe, "uninstall");
    regular.kill();
    await regular.exited;
  }
}

let t3, host;
try {
  t3 = fakeT3();
  const save = (name, data) => writeFileSync(home + "/" + name, JSON.stringify(data), { mode: 0o600 });
  save("envs.json", { version: 1, home: "studio", machines: [{ id: "studio", label: "Studio", via: "link", origins: [t3.url.origin] }] });
  save("credentials.json", { version: 1, machines: { studio: {
    token: "fixture", issuedAt: Date.now(), expiresAt: Date.now() + 86400000,
    scopes: ["orchestration:read", "orchestration:operate"],
  } } });
  writeFileSync(home + "/terminal-browser", [
    "#!/bin/sh", "set -eu", 'test "$1" = open', 'cd "$(dirname "$2")"',
    'pwd > "$HOME/view"', "read -r key", "",
  ].join("\n"), { mode: 0o700 });
  const lua = Bun.spawnSync([binary, "lua"], { cwd: home, env, stdout: "pipe", stderr: "pipe" });
  assert.equal(lua.exitCode, 0, lua.stderr.toString());
  const config = lua.stdout.toString();
  assert(config.includes('TR3X_STATE_DIR = "' + home + '"'));
  assert.equal(config.split("\nsync()\n").length, 2);
  mkdirSync(home + "/config/rex", { recursive: true });
  writeFileSync(home + "/config/rex/init.lua", config.replace("\nsync()\n", "\n"));
  host = Bun.spawn([rex, "server", "run", "--listen", socket, "--config", home + "/config/rex/init.lua",
    "--restore=false", "--state-dir", home + "/state", "--no-fs"], { cwd: home, env, stdout: "ignore", stderr: "ignore" });
  await until(() => existsSync(home + "/rex.sock"), () => "Rex server failed to start");
  await exercise();
  await sideBySide();
} finally {
  if (host) {
    host.kill();
    await host.exited;
  }
  t3?.stop(true);
  rmSync(home, { recursive: true, force: true });
}
