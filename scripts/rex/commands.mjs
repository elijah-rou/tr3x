import assert from "node:assert/strict";

export function checkPrompt({ prompt, has }) {
  if (prompt.title === "T3 Commands") {
    assert.equal(prompt.placeholder, "Type to filter");
    assert(prompt.items.every(item => !/^T3\s/i.test(item.title)), "Command rows repeat the picker title");
    assert.deepEqual(prompt.items.filter(item => item.id.startsWith("go:")).map(item => item.title), [
      "New thread…", "Open project…", "Inbox · Go to thread that needs you", "Answer a request…",
      "Parent thread", "Go to subagent", "Open links and files…",
    ]);
    assert(!prompt.items.some(item => /Visual|Delete|Quit|Approve Always/.test(item.title)));
    for (const [name, title, detail] of [
      ["settings", "Settings…", "Ctrl+,"], ["inspect", "Inspect turns…", "Ctrl+Shift+I"],
      ["copy", "Copy…", "Ctrl+Shift+C"], ["agents", "Agents dashboard…", "Ctrl+."],
      ["controls", "Thread controls…", "Ctrl+D"], [null, "Show pull request", "#42 · Open"],
      [null, "Model, effort and access…", "test"],
    ]) {
      const row = prompt.items.find(item => item.title === title);
      if (name && !has(name)) assert(!row, title);
      else assert.equal(row?.detail, detail, title);
    }
  }
}

export async function draft({ has, chat, key, pick, shows, installation, until, performed, session_id, run, window, layers, block_id }) {
  if (has("settings")) {
    for (const shortcut of ["ctrl+g", "ctrl+shift+p"]) {
      key(chat, shortcut);
      await pick("Settings…", true, "T3 Commands");
      await pick("Thread", false);
      await shows(chat, "unsentdraft");
    }
  }
  if (has("inspect")) {
    key(chat, "ctrl+shift+p");
    await pick("Inspect turns…");
    await pick("Turn diff", false);
    await shows(chat, "unsentdraft");
  }
  if (has("agents")) {
    key(chat, "ctrl+shift+p");
    await pick("Agents dashboard…");
    const dashboard = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing dashboard");
    const board = { session: session_id, block: dashboard.block_id };
    await shows(board, "Retry cap");
    key(board, "esc");
    await until(() => layers().length === 1, () => "Agents still open");
    await shows(chat, "unsentdraft");
  }
  if (installation) {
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
}

export async function shortcut({ has, chat, key, pick }) {
  key(chat, "ctrl+shift+p");
  await pick(has("settings") ? "Settings…" : "Find thread…", false, "T3 Commands");
  key(chat, "ctrl+g");
  await pick(has("inspect") ? "Inspect turns…" : "Rename…", false, "T3 Commands");
}

export async function completion({ has, chat, key, pick, shows }) {
  await shows(chat, "Ctrl+Shift+P Commands");
  const prefix = has("inspect") ? "/ins" : "/ren";
  key(chat, ...prefix);
  await shows(chat, has("inspect") ? "Review tool calls and changes by turn" : "Rename this thread");
  await shows(chat, prefix);
  key(chat, "ctrl+shift+p");
  await pick(has("copy") ? "Copy…" : "Find thread…", false, "T3 Commands");
  key(chat, "x");
  await shows(chat, prefix + "x");
  key(chat, "ctrl+c");
  await shows(chat, "Ctrl+Shift+P Commands");
}

export async function multiple({ chat, key, until, layers, block_id, session_id, shows, run, has, prompts, performed }) {
  key(chat, ..."unsentdraft", "left", "left", "ctrl+shift+p");
  const search = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing private command search");
  const fallback = { session: session_id, block: search.block_id };
  await shows(fallback, has("inspect") ? "Inspect turns" : "Find thread");
  const lines = run("capture", "--trim", "-b", fallback.block).split("\n").map(line => line.trim());
  assert.deepEqual(lines.filter(line => line.startsWith("T3 ")), ["T3 Commands"]);
  if (has("inspect")) await shows(fallback, "Ctrl+Shift+I");
  if (has("settings")) {
    key(fallback, ..."t3", "space", ..."settings", "enter");
    await shows(fallback, "Connections");
  } else {
    key(fallback, ..."t3", "space", ..."rename");
    await shows(fallback, "Rename…");
    assert(!run("capture", "--trim", "-b", fallback.block).includes("Find thread"));
  }
  key(fallback, "esc");
  await until(() => layers().length === 1, () => "Panel still open after search");
  if (has("inspect")) {
    key(chat, "ctrl+shift+p");
    const second = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing second command search");
    const inspectPanel = { session: session_id, block: second.block_id };
    await shows(inspectPanel, "Inspect turns");
    key(inspectPanel, ..."t3", "space", ..."inspect", "enter");
    await shows(inspectPanel, "Turn diff");
    key(inspectPanel, "esc");
    await until(() => layers().length === 1, () => "Inspect still open after search");
  }
  if (has("copy")) {
    key(chat, "ctrl+shift+c");
    const copy = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing Copy");
    const pane = { session: session_id, block: copy.block_id };
    await shows(pane, "fn limit");
    key(pane, "esc");
    await until(() => layers().length === 1, () => "Copy still open");
  }
  key(chat, "z");
  await shows(chat, "unsentdrazft");
  key(chat, "ctrl+c");
  await shows(chat, "Ctrl+Shift+P Commands");
  assert.deepEqual(prompts, []);
  assert.deepEqual(performed, []);
}
