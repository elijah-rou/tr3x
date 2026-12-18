import assert from "node:assert/strict";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";

export function checkPrompt({ prompt, has }) {
  if (prompt.title.startsWith("Thread controls · ")) {
    const details = Object.fromEntries(prompt.items.map(row => [row.title, row.detail]));
    assert.deepEqual(Object.entries(details).filter(([, text]) => text), [
      ...(has("copy") ? [["Copy…", "Ctrl+Shift+C"]] : []),
      ...(has("inspect") ? [["Inspect turns…", "Ctrl+Shift+I"]] : []),
      ["Change model…", "test"],
      ...(has("settings") ? [["Settings…", "Ctrl+,"]] : []),
      ...(has("agents") ? [["Agent dashboard…", "Ctrl+."]] : []),
      ["Show pull request", "#42 · Open"],
    ]);
    assert(prompt.items.every(row => !row.subtitle || row.subtitle !== row.detail));
    assert.equal(prompt.items.find(row => row.title === "Show pull request").subtitle, undefined);
    assert(prompt.placeholder.includes("Atlas") && prompt.placeholder.includes("feature"));
  }
}

export async function shortcut({ key, chat, pick }) {
  key(chat, "ctrl+d");
  await pick("Settle thread", false, "Thread controls · Idle");
}

export async function native({ run, block_id, pick, has, action, response, preview, chat, key }) {
  key(chat, "ctrl+d");
  await pick("Settle thread", false);
  run("send", "--submit", "-b", block_id, "/controls");
  await pick(has("copy") ? "Copy…" : "Settle thread", false);
  if (preview && has("copy")) {
    const nested = action("controls");
    await pick("Copy…");
    await pick("fn limit(n: u32) -> u32 {", false);
    await response(nested);
  }
}

export async function confirm({ rex, socket, session_id, block_id, home, env, pick, layers, action, until, prompts, thread, responses, commands, response }) {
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
  console.log("Rex showed pickers from the app and CLI and rejected stale Settle");
}

export async function terminal({ key, chat, until, layers, shows, run, commands, home, panel, has }) {
  key(chat, "ctrl+d");
  const layer = await until(() => layers().find(b => b.block_id !== chat.block), () => "Ctrl+D did not open controls");
  const menu = { session: chat.session, block: layer.block_id };
  await shows(menu, "Settle thread");
  const controlsText = run("capture", "--trim", "-b", menu.block);
  if (has("copy")) assert.match(controlsText, /Copy…\s+Ctrl\+Shift\+C/);
  else assert(!controlsText.includes("Copy…"));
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
}
