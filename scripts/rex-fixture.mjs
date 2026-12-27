import assert from "node:assert/strict";
import { existsSync, mkdtempSync } from "node:fs";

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

export function fakeT3() {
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

export const home = mkdtempSync("/tmp/tr3x-rex-");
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
function submit(pane, text) {
  run("send", "-b", pane.block, text);
  key(pane, "enter");
}
function shows(pane, text) {
  const screen = () => run("capture", "--trim", "-b", pane.block);
  return until(() => screen().includes(text), () => "Missing " + text + "\n" + screen());
}
function clipboard({ session, block }, expected) {
  const request = JSON.stringify({ block_id: block, args: {} });
  const data = () => JSON.parse(run("api", "call", "-s", session, "com.superlogical.terminal.clipboard_read", request)).data;
  return until(() => data() === expected, () => "Clipboard mismatch " + JSON.stringify(data()));
}

export const fixture = {
  binary, rex, socket, env, home, thread, shell, config, changes, commands,
  ranges, exchange, tickets: () => settingsTickets, unexpected,
  message, code, prompt, diff, run, open, panel, key, submit, shows, clipboard, until,
};
