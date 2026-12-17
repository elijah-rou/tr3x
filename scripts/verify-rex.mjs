#!/usr/bin/env bun
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

async function exercise() {
  const chat = open("chat", "studio/coast", "--passive");
  await shows(chat, "Bounded retries");
  const layers = () => JSON.parse(run("block", "ls", "-s", chat.session, "--json")).blocks;
  async function slash(command) {
    run("send", "--submit", "-b", chat.block, command);
    const layer = await until(() => layers().find(b => b.block_id !== chat.block), () => "No layer for " + command);
    return { session: chat.session, block: layer.block_id };
  }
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
  assert.deepEqual(commands, []);
  console.log("Ctrl+D opened controls and cancelling Archive left the thread alone");

  const controls = panel("controls");
  await shows(controls, "Settle thread");
  key(controls, ..."settle", "enter");
  await until(() => commands.length, () => "No settle command");
  assert.equal(commands[0].type, "thread.settle");
  assert.equal(commands[0].threadId, "coast");
  console.log("Settle targeted the focused thread");

  const inspect = panel("inspect");
  await shows(inspect, "Turn diff");
  key(inspect, "enter");
  await shows(inspect, "+n.min(64)");
  key(inspect, "c");
  await clipboard(inspect, diff);
  assert.deepEqual(ranges, [{ threadId: "coast", fromTurnCount: 0, toTurnCount: 1 }]);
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
  assert.equal(commands.length, 1);
  assert.deepEqual(unexpected, []);
  console.log("Dashboard reported both display sizes to the browser stand-in and cleaned up");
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
  writeFileSync(home + "/init.lua", "");
  host = Bun.spawn([rex, "server", "run", "--listen", socket, "--config", home + "/init.lua",
    "--restore=false", "--state-dir", home + "/state", "--no-fs"], { cwd: home, env, stdout: "ignore", stderr: "ignore" });
  await until(() => existsSync(home + "/rex.sock"), () => "Rex server failed to start");
  await exercise();
} finally {
  if (host) {
    host.kill();
    await host.exited;
  }
  t3?.stop(true);
  rmSync(home, { recursive: true, force: true });
}
