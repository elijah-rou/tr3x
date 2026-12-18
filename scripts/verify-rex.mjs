#!/usr/bin/env bun
import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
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
const message = "Can you verify every failure path?\n\n" + "The earlier text should stay visible when scrolling.\n".repeat(35) + "Especially a delayed response.  \n";
const diff = "diff --git a/lib.rs b/lib.rs\n--- a/lib.rs\n+++ b/lib.rs\n@@ -1 +1 @@\n-n\n+n.min(64)\n";
const thread = {
  id: "coast", projectId: "atlas", title: "Retry cap", branch: "feature",
  modelSelection: { instanceId: "codex", model: "test" },
  runtimeMode: "approval-required", interactionMode: "default",
  status: "completed", latestRunId: "r", createdAt: now, updatedAt: now,
  pullRequests: [{ number: 42, url: "https://example.invalid/retry/pull/42", linkedAt: now, snapshot: { state: "open" } }],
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
    turnItems: [
      { type: "user_message", id: "u", runId: "r", threadId: thread.id, status: "completed", ordinal: 0, updatedAt: now, text: message },
      { type: "command_execution", id: "cmd", runId: "r", threadId: thread.id, status: "completed", ordinal: 1, updatedAt: now, input: "cargo test --lib", output: "ok" },
      { type: "assistant_message", id: "a", runId: "r", threadId: thread.id,
        status: "completed", ordinal: 2, updatedAt: now, text: "Bounded retries\n\n~~~rust\n" + code + "~~~" },
    ],
    checkpoints: [{ threadId: thread.id, id: "check", runId: "r", status: "ready", appRunOrdinal: 1 }],
  },
};
const prompt = "The map uses gray for roads and orange for construction. Which color should we use for the new bike lanes so they stand out on both the light and dark maps?";
const question = {
  snapshotSequence: 1,
  projection: {
    thread: shell.threads[1],
    runs: [{ id: "r", ordinal: 1, status: "running", startedAt: now }],
    runtimeRequests: [{ id: "ask", kind: "user_input", status: "pending" }],
    turnItems: [{
      id: "q", type: "user_input_request", threadId: "other", runId: "r", requestId: "ask", status: "pending", ordinal: 0,
      questions: [
        { id: "color", question: prompt, options: [{ label: "Red" }, { label: "Blue" }] },
        { id: "style", question: "Which line style?", options: [{ label: "Solid" }, { label: "Dotted", value: "dots" }] },
      ],
    }],
  },
};
const config = {
  providers: [{ instanceId: "codex", driver: "codex", status: "ready", models: [{ slug: "test" }, { slug: "fast", name: "Fast" }] }],
  settings: {
    promptSuggestionsEnabled: true, responseStreamingMode: "paragraph", defaultModelSelection: null,
    sidebarAutoSettleAfterDays: 7, enableProviderUpdateChecks: true, privateField: "never-in-a-picker",
  },
};
const changes = [];
const exchange = [];
let settingsTickets = 0;
const commands = [];
const ranges = [];
const unexpected = [];

function fakeT3() {
  return Bun.serve({
    hostname: "127.0.0.1", port: 0,
    async fetch(req, server) {
      if (server.upgrade(req)) return;
      const path = new URL(req.url).pathname;
      switch (path) {
        case "/.well-known/t3/environment":
          return Response.json({
            environmentId: "studio", label: "Studio", orchestrationProtocolVersion: 2,
            capabilities: { threadSettlement: true, threadSnooze: true }, serverVersion: "0.1.17",
          });
        case "/oauth/token":
          exchange.push(Object.fromEntries(new URLSearchParams(await req.text())));
          return Response.json({ token_type: "Bearer", scope: "settings:write", access_token: "settings-fixture", expires_in: 3600 });
        case "/api/auth/websocket-ticket/rpc":
          if (req.headers.get("authorization") === "Bearer settings-fixture") settingsTickets++;
          return Response.json({ ticket: "fixture" });
        case "/api/orchestration/shell": return Response.json(shell);
        case "/api/orchestration/threads/coast/bounded": return Response.json(snapshot);
        case "/api/orchestration/threads/other/bounded": return Response.json(question);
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
            return chunk({ kind: "snapshot", ...(payload.threadId === "other" ? question : snapshot) }, { kind: "synchronized" });
          case "orchestration.subscribePromptSuggestion": return;
          case "vcs.listRefs":
            assert.equal(payload.cwd, home);
            return send({ refs: [], isRepo: false });
          case "assets.createUrl":
            assert.deepEqual(payload.resource, { _tag: "project-favicon", cwd: home });
            return send({ relativeUrl: "/project-favicon-missing" });
          case "peerLinks.list": return send([]);
          case "server.refreshProviders":
          case "server.getConfig": return send(config);
          case "server.getSettings": return send(config.settings);
          case "server.updateSettings":
            changes.push(payload);
            Object.assign(config.settings, payload.patch);
            return send(config.settings);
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
  const performed = [];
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
      if (type === "event" && payload.type === "client_perform_requested") {
        performed.push(payload.payload);
        request("client.reply", { call_id: payload.payload.call_id, result: {} });
      }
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
  async function pick(label, choose = true, expectedTitle) {
    const { call_id, prompt } = await until(() => prompts.shift(), () => "Missing native picker for " + label);
    assert(!JSON.stringify(prompt).includes("never-in-a-picker"));
    assert(!JSON.stringify(prompt).includes("unsentdraft"));
    if (expectedTitle) assert.equal(prompt.title, expectedTitle);
    if (prompt.title.startsWith("Thread controls · ")) {
      const details = Object.fromEntries(prompt.items.map(row => [row.title, row.detail]));
      assert.deepEqual(Object.entries(details).filter(([, text]) => text), [
        ["Copy…", "Ctrl+Shift+C"], ["Inspect turns…", "Ctrl+Shift+I"],
        ["Change model…", "test"], ["Settings…", "Ctrl+,"],
        ["Agent dashboard…", "Ctrl+."], ["Show pull request", "#42 · Open"],
      ]);
      assert(prompt.items.every(row => !row.subtitle || row.subtitle !== row.detail));
      assert.equal(prompt.items.find(row => row.title === "Show pull request").subtitle, undefined);
      assert(prompt.placeholder.includes("Atlas") && prompt.placeholder.includes("feature"));
    }
    if (prompt.title === "Inspect turns") {
      const diff = prompt.items.find(row => row.title === "Turn diff");
      assert.equal(diff.detail, "Checkpoint 0 → 1");
      assert.equal(diff.subtitle, undefined);
      assert.equal(prompt.items.find(row => row.title === "cargo test --lib")?.detail, "Turn 1");
    }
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
    if (prompt.title === "Copy") {
      assert(!/Messages · Markdown|Code blocks|Commands/.test(JSON.stringify(prompt.items)));
      const icons = Object.fromEntries(prompt.items.map(item => [item.title, item.icon]));
      assert.equal(icons["Can you verify every failure path?"], "person");
      assert.equal(icons["Bounded retries"], "star");
      assert.equal(icons["cargo test --lib"], "terminal");
      assert.equal(icons["fn limit(n: u32) -> u32 {"], "code");
      assert.equal(icons["Copy thread link"], "link");
      assert.equal(icons["Expand preview…"], "document");
    }
    if (prompt.title === "T3 Commands") {
      assert.equal(prompt.placeholder, "Type to filter");
      assert(prompt.items.every(item => !/^T3\s/i.test(item.title)), "Command rows repeat the picker title");
      assert.deepEqual(prompt.items.filter(item => item.id.startsWith("go:")).map(item => item.title), [
        "New thread…", "Open project…", "Inbox · Go to thread that needs you", "Answer a request…",
        "Parent thread", "Go to subagent", "Open links and files…",
      ]);
      assert(!prompt.items.some(item => /Visual|Delete|Quit|Approve Always/.test(item.title)));
      for (const [title, detail] of [
        ["Settings…", "Ctrl+,"], ["Inspect turns…", "Ctrl+Shift+I"],
        ["Copy…", "Ctrl+Shift+C"], ["Agents dashboard…", "Ctrl+."],
        ["Thread controls…", "Ctrl+D"], ["Show pull request", "#42 · Open"],
        ["Model, effort and access…", "test"],
      ]) {
        assert.equal(prompt.items.find(item => item.title === title)?.detail, detail, title);
      }
    }
    const item = prompt.items.find(row => row.title === label);
    assert(item, "Missing " + label + " in " + prompt.title);
    const result = choose ? { ids: [item.id] } : { cancelled: true };
    const answeredAt = performance.now();
    await response(request("client.reply", { call_id, result }));
    return answeredAt;
  }
  async function checkSettings() {
    const name = preview ? "TR3X Preview" : "TR3X";
    const path = home + "/config/" + (preview ? "tr3x-preview" : "tr3x") + "/settings.json";
    const open = action("controls");
    await pick("Settings…");
    await pick("Thread");
    await pick("Access", false);
    await response(open);
    run("send", "--submit", "-b", block_id, "/settings");
    await pick("Connections");
    await pick("Studio", false);
    const display = action("settings");
    await pick(name);
    await pick("Chat width");
    await pick("Wide");
    await pick("Done");
    await response(display);
    assert.equal(JSON.parse(readFileSync(path)).chatWidth, "wide");
    if (preview) {
      const readOnly = action("settings");
      await pick("T3 Code");
      await pick("Prompt suggestions");
      await pick("Shared settings require access", false);
      await response(readOnly);
      const manual = action("settings");
      await pick(name);
      await pick("Preview updates");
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
  async function dismissAgents() {
    const dashboard = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing dashboard");
    const board = { session: session_id, block: dashboard.block_id };
    await shows(board, "Retry cap");
    key(board, "esc");
    await until(() => layers().length === 1, () => "Agents still open");
  }
  async function dismissCopyLayer() {
    const layer = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing copy layer");
    const local = { session: session_id, block: layer.block_id };
    await shows(local, "fn limit");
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
    await response(request("client.keymap", { actions: [
      {name: "client.palette.toggle", kind: "client", title: "Command Palette"},
      {name: "session.select", kind: "client", title: "Select session"},
      {name: "client.find.open", kind: "client", title: "Find"},
      {name: "client.url.open", kind: "client", title: "Open URL", args: {
        type: "object", properties: {url: {type: "string"}}, required: ["url"],
      }},
      {name: "client.quit", kind: "client", title: "Quit"},
    ] }));
    await shows(chat, "Ctrl+Shift+P Commands");
    key(chat, ..."unsentdraft");
    for (const shortcut of ["ctrl+g", "ctrl+shift+p"]) {
      key(chat, shortcut);
      await pick("Settings…", true, "T3 Commands");
      await pick("Thread", false);
      await shows(chat, "unsentdraft");
    }
    key(chat, "ctrl+shift+p");
    await pick("Inspect turns…");
    await pick("Turn diff", false);
    await shows(chat, "unsentdraft");
    key(chat, "ctrl+shift+p");
    await pick("Agents dashboard…");
    await dismissAgents();
    await shows(chat, "unsentdraft");
    if (preview) {
      key(chat, "ctrl+shift+p");
      await pick("New thread…");
      const opened = await until(() => performed.shift(), () => "Missing new thread handoff");
      assert.equal(opened.action, "session.select");
      assert.equal(opened.args.session_id, session_id);
      const tabs = JSON.parse(run("session", "inspect", session_id, "--json")).windows;
      const tab = tabs.find(w => w.window_id === opened.args.window_id);
      assert(tab && tab.window_id !== window.window_id);
      await shows({block: tab.layers[0].blocks[0].block_id}, "Atlas");
      run("window", "close", "-s", session_id, tab.window_id);
      await until(() => layers().length === 1, () => "New thread tab still open");
      await shows(chat, "unsentdraft");
    }
    key(chat, "left", "left");
    for (const [chord, label, title] of [
      ["ctrl+shift+p", "Settings…", "T3 Commands"],
      ["ctrl+g", "Inspect turns…", "T3 Commands"],
      ["ctrl+d", "Settle thread", "Thread controls · Idle"],
      ["ctrl+,", "Connections", preview ? "Settings · Preview" : "Settings"],
      ["ctrl+shift+c", "Bounded retries", "Copy"],
      ["ctrl+shift+i", "Turn diff", "Inspect turns"],
    ]) {
      key(chat, chord);
      await pick(label, false, title);
      await shows(chat, "unsentdraft");
    }
    key(chat, "ctrl+.");
    await dismissAgents();
    key(chat, "z");
    await shows(chat, "unsentdrazft");
    key(chat, "ctrl+e", "ctrl+u");
    await shows(chat, "Ctrl+Shift+P Commands");
    key(chat, "/", ..."ins");
    await shows(chat, "Review tool calls and changes by turn");
    await shows(chat, "/ins");
    key(chat, "ctrl+shift+p");
    await pick("Copy…", false, "T3 Commands");
    key(chat, "x");
    await shows(chat, "/insx");
    key(chat, "ctrl+c");
    await shows(chat, "Ctrl+Shift+P Commands");
    assert.deepEqual(performed, []);
    assert.equal(commands.length, before);
    if (!preview) console.log("T3-only search and direct shortcuts preserved Reply text and cursor in native pickers");
    await checkSettings();
    await response(request("session.own_block", { session_id, block_ids: [block_id], mode: "take" }));
    const address = "https://example.invalid/example?a=1&b=2";
    run("send", "--submit", "-b", block_id, "/browse " + address);
    const open = await until(() => performed.shift(), () => "Missing Rex link handoff\n" + run("capture", "--trim", "-b", block_id));
    assert.equal(open.action, "client.url.open");
    assert.equal(open.args.url, address);
    assert.equal(layers().length, 1);
    assert(!existsSync(home + "/browser-started"));
    if (!preview) console.log("Open handed the exact link to the Rex client owning the chat");
    key(chat, "ctrl+d");
    await pick("Settle thread", false);
    for (const [command, label] of [["/copy", "fn limit(n: u32) -> u32 {"], ["/controls", "Copy…"], ["/inspect", "Turn diff"]]) {
      run("send", "--submit", "-b", block_id, command);
      await pick(label, false);
    }
    assert.equal(layers().length, 1);
    if (preview) {
      const nested = action("controls");
      await pick("Copy…");
      await pick("fn limit(n: u32) -> u32 {", false);
      await response(nested);
      assert.equal(commands.length, before);
      console.log("Preview routed Reply, New thread and nested pickers to its own Rex actions");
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
    const expand = action("copy");
    await pick("Expand preview…");
    await response(expand);
    const expanded = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing expanded Copy");
    const large = { session: session_id, block: expanded.block_id };
    await response(request("session.own_block", { session_id, block_ids: [large.block], mode: "take" }));
    await shows(large, "fn limit");
    await until(() => inspectWindow().focused_block_id === large.block, () => "Copy left focus in Reply");
    key(large, ..."delayed");
    await shows(large, "Can you verify");
    await shows(large, "Especially a delayed");
    key(large, "home");
    await shows(large, "The earlier text");
    key(large, "end");
    await shows(large, "Especially a delayed");
    key(large, "enter");
    await clipboard(large, message);
    await until(() => layers().length === 1, () => "Expanded Copy still open");
    assert.equal(inspectWindow().focused_block_id, block_id);
    console.log("Native Copy used text and icons. Expanded Copy searched and copied the entire multiline message");
    const copy = action("controls");
    await pick("Copy…");
    await pick("fn limit(n: u32) -> u32 {");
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
      key(chat, ..."unsentdraft", "left", "left", "ctrl+shift+p");
      const search = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing private command search");
      const fallback = { session: session_id, block: search.block_id };
      await shows(fallback, "Inspect turns");
      const lines = run("capture", "--trim", "-b", fallback.block).split("\n").map(line => line.trim());
      assert.deepEqual(lines.filter(line => line.startsWith("T3 ")), ["T3 Commands"]);
      await shows(fallback, "Ctrl+Shift+I");
      key(fallback, ..."t3", "space", ..."settings", "enter");
      await shows(fallback, "Connections");
      key(fallback, "esc");
      await until(() => layers().length === 1, () => "Settings still open after search");
      key(chat, "ctrl+shift+p");
      const second = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing second command search");
      const inspectPanel = { session: session_id, block: second.block_id };
      await shows(inspectPanel, "Inspect turns");
      key(inspectPanel, ..."t3", "space", ..."inspect", "enter");
      await shows(inspectPanel, "Turn diff");
      key(inspectPanel, "esc");
      await until(() => layers().length === 1, () => "Inspect still open after search");
      key(chat, "ctrl+shift+c");
      await dismissCopyLayer();
      key(chat, "z");
      await shows(chat, "unsentdrazft");
      key(chat, "ctrl+c");
      await shows(chat, "Ctrl+Shift+P Commands");
      assert.deepEqual(prompts, []);
      assert.deepEqual(performed, []);
      await response(action("settings"));
      const settings = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing private settings layer");
      const local = { session: session_id, block: settings.block_id };
      await shows(local, "Connections");
      key(local, "esc");
      await until(() => layers().length === 1, () => "Settings layer still open");
      assert.deepEqual(prompts, []);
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
  key(chat, "tab");
  const model = await until(() => layers().find(b => b.block_id !== chat.block), () => "Tab did not open Model");
  const modelPicker = { session: chat.session, block: model.block_id };
  await shows(modelPicker, "Fast");
  key(modelPicker, "esc");
  await until(() => layers().length === 1, () => "Model picker still open");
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
  const picker = await slash("/copy");
  await shows(picker, "fn limit");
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
  const controlsText = run("capture", "--trim", "-b", menu.block);
  assert.match(controlsText, /Copy…\s+Ctrl\+Shift\+C/);
  assert.match(controlsText, /Change model…\s+test/);
  assert.match(controlsText, /Show pull request\s+#42 · Open/);
  assert.doesNotMatch(controlsText, /^\s*(Thread|Workspace|Organize|Running)\s*$/m);
  key(menu, ..."archive", "enter");
  await shows(menu, "Cancel");
  key(menu, "enter");
  await until(() => layers().length === 1, () => "Controls still open after cancelling");
  assert.equal(commands.length, 1);
  console.log("Ctrl+D opened controls and cancelling Archive left the thread alone");

  const held = home + "/drafts/studio_coast.json";
  mkdirSync(home + "/drafts", { recursive: true });
  writeFileSync(held, JSON.stringify({ model: "codex/fast", effort: null }), { flag: "wx" });
  const controls = panel("controls");
  await shows(controls, "Settle thread");
  assert.match(run("capture", "--trim", "-b", controls.block), /Change model…\s+Fast/);
  rmSync(held);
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

  shell.projects.push({ id: "bay", title: "Bay", workspaceRoot: "/bay" });
  shell.threads.push({ ...thread, id: "map", title: "Map colors", projectId: "bay" });
  const agents = panel("agents");
  await shows(agents, "1 needs you");
  await shows(agents, "Map colors");
  const grouped = run("capture", "--trim", "-b", agents.block);
  assert.match(grouped, /Needs input.*Atlas.*Pick a color.*Completed.*Atlas.*Retry cap.*Bay.*Map colors/s);
  key(agents, ..."atlas", "space", ..."color", "enter");
  await shows(agents, "Pick a color");
  await shows(agents, "Copy thread link");
  console.log("Agent dashboard found the thread awaiting input");

  const dashboard = await slash("/visual");
  await shows(dashboard, "Agent dashboard");
  for (const [columns, rows, cell_width_px, cell_height_px] of [[181, 40, 16, 39], [38, 10, 8, 16]]) {
    const args = { columns, rows, cell_width_px, cell_height_px };
    const request = JSON.stringify({ block_id: dashboard.block, args });
    run("api", "call", "-s", dashboard.session, "com.superlogical.terminal.resize", request);
    await shows(dashboard, "Pick a color");
  }
  key(dashboard, "down", "down");
  await shows(dashboard, "Map colors");
  const narrow = run("capture", "--trim", "-b", dashboard.block);
  assert.match(narrow, /Completed.*Bay.*Map colors/s);
  key(dashboard, "esc");
  await until(() => layers().length === 1, () => "Dashboard still open");
  assert(!run("actions", "--json").includes("t3_visual"));
  key(inspect, "v");
  await shows(inspect, "+n.min(64)");
  assert.equal(JSON.parse(run("block", "ls", "-s", inspect.session, "--json")).blocks.length, 1);
  assert(!existsSync(home + "/browser-started"));
  assert.equal(commands.length, 2);
  assert.deepEqual(unexpected, []);
  console.log("One dashboard grouped threads by status and project at wide and narrow sizes without a browser");
}

async function answerQuestion() {
  const before = commands.length;
  const chat = open("chat", "studio/other", "--passive");
  const send = (...keys) => run("send-key", "-s", chat.session, ...keys);
  const capture = format => run("capture", "--format=" + format, "--trim", "-b", chat.block);
  const reply = () => capture("text").split("◆ ").at(-1).replace(/\s+/g, " ");
  const choices = () => capture("vt").split("◆").at(-1);
  const selected = text => until(() => choices().includes("\x1b[7m" + text), () => "No focus on " + text);
  await shows(chat, "2 Blue");
  assert(reply().startsWith(prompt + " 1 Red 2 Blue"), reply());
  send(..."gren", "left", "tab");
  await selected("1 Red");
  send("tab");
  await selected("2 Blue");

  const args = { columns: 38, rows: 10, cell_width_px: 8, cell_height_px: 16 };
  const request = JSON.stringify({ block_id: chat.block, args });
  run("api", "call", "-s", chat.session, "com.superlogical.terminal.resize", request);
  await until(() => reply().includes("PgDn"), reply);
  const first = reply().split(" PgUp")[0];
  send("pagedown");
  await until(() => reply().includes("dark maps?"), reply);
  assert.equal(first + " " + reply().split(" PgUp")[0], prompt);
  await selected("2 Blue");
  send("pageup");
  await until(() => reply().startsWith(first), reply);
  send("tab");
  await until(() => choices().includes("\x1b[2m2 Blue"), reply);
  send("e");
  await until(() => reply().includes("› green"), reply);
  const window = JSON.parse(run("session", "inspect", chat.session, "--json")).windows[0];
  assert.equal(window.layers.length, 1);
  assert.equal(window.focused_block_id, chat.block);
  assert.equal(commands.length, before);
  send("enter");
  await until(() => reply().startsWith("Which line style? 1 Solid 2 Dotted"), reply);
  send("shift+tab");
  await selected("2 Dotted");
  send("enter");
  await until(() => commands.length > before, () => "No answers submitted");
  assert.equal(commands.length, before + 1);
  const answer = commands.at(-1);
  assert.equal(answer.type, "runtime-request.respond");
  assert.equal(answer.threadId, "other");
  assert.equal(answer.requestId, "ask");
  assert.deepEqual(answer.answers, { color: "green", style: "dots" });
  assert.deepEqual(unexpected, []);
  console.log("Long questions stayed readable and Tab returned from the options to the draft");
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
  const registry = JSON.parse(readFileSync(stable + "/credentials.json"));
  registry.machines.studio.scopes = ["orchestration:read", "orchestration:operate"];
  writeFileSync(stable + "/credentials.json", JSON.stringify(registry));
  shell.threads = [thread];
  shell.projects = [{ ...shell.projects[0], workspaceRoot: home }];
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
  mkdirSync(home + "/config/tr3x", { recursive: true });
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
    assert(after.actions.some(a => a.name === "t3_preview_commands"));
    assert(!after.actions.some(a => a.name === "t3_preview_visual"));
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
    if (process.platform === "linux") {
      const request = JSON.stringify({ block_id: chat.block, args: {} });
      const pid = JSON.parse(run("api", "call", "-s", testId, "com.superlogical.terminal.process", request)).child.pid;
      const program = () => readlinkSync("/proc/" + pid + "/exe");
      assert.equal(program(), exe);
      key(chat, ..."unfinished");
      await shows(chat, "unfinished");
      copyFileSync(exe, exe + ".next");
      renameSync(exe + ".next", exe);
      assert.equal(program(), exe + " (deleted)");
      await shows(chat, "unfinished");
      key(chat, "ctrl+u");
      await until(() => program() === exe, () => "Reply did not refresh after replacing Preview");
      await shows(chat, "Ctrl+Shift+P Commands");
      checkSessions();
    }
    await palette(chat, layers, true);
    assert.equal(readFileSync(ordinary, "utf8"), settings);
    assert.equal(JSON.parse(readFileSync(home + "/config/tr3x-preview/settings.json")).chatWidth, "wide");
    assert(!existsSync(preview + "/settings-access.json"));
    assert.match(await cli(exe, "settings-access"), /read only/);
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

async function settingsAccess(server) {
  const dir = home + "/host";
  const preview = dir + ".preview";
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
    const proc = Bun.spawn([binary, "--preview", ...args], {
      cwd: home, stdout: "pipe", stderr: "pipe", timeout: 12000,
      env: { ...env, TR3X_STATE_DIR: dir, TR3X_T3_COMMAND: t3 },
    });
    const [code, out, err] = await Promise.all([proc.exited, proc.stdout.text(), proc.stderr.text()]);
    assert(!out.includes("settings-fixture") && !err.includes("settings-fixture"));
    assert.equal(code, 0, err);
    return out;
  }
  const before = changes.length;
  const file = preview + "/settings-access.json";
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
  assert.equal(settingsTickets, 1);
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

let t3, host;
try {
  t3 = fakeT3();
  const save = (name, data) => writeFileSync(home + "/" + name, JSON.stringify(data), { mode: 0o600 });
  save("envs.json", { version: 1, home: "studio", machines: [{ id: "studio", label: "Studio", via: "link", origins: [t3.url.origin] }] });
  save("credentials.json", { version: 1, machines: { studio: {
    token: "fixture", issuedAt: Date.now(), expiresAt: Date.now() + 86400000,
    scopes: ["orchestration:read", "orchestration:operate", "settings:write"],
  } } });
  writeFileSync(home + "/terminal-browser", '#!/bin/sh\ntouch "$HOME/browser-started"\nexit 1\n', { mode: 0o700 });
  const lua = Bun.spawnSync([binary, "lua"], { cwd: home, env, stdout: "pipe", stderr: "pipe" });
  assert.equal(lua.exitCode, 0, lua.stderr.toString());
  const config = lua.stdout.toString();
  assert(config.includes('TR3X_STATE_DIR = "' + home + '"'));
  const startup = "\nif rex.after then\n  rex.after(0, sync)\nelse\n  sync()\nend\n";
  assert.equal(config.split(startup).length, 2);
  mkdirSync(home + "/config/rex", { recursive: true });
  writeFileSync(home + "/config/rex/init.lua", config.replace(startup, "\n"));
  host = Bun.spawn([rex, "server", "run", "--listen", socket, "--config", home + "/config/rex/init.lua",
    "--restore=false", "--state-dir", home + "/state", "--no-fs"], { cwd: home, env, stdout: "ignore", stderr: "ignore" });
  await until(() => existsSync(home + "/rex.sock"), () => "Rex server failed to start");
  await exercise();
  await answerQuestion();
  await sideBySide();
  await settingsAccess(t3);
} finally {
  if (host) {
    host.kill();
    await host.exited;
  }
  t3?.stop(true);
  rmSync(home, { recursive: true, force: true });
}
