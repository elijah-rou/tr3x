import assert from "node:assert/strict";
import { existsSync } from "node:fs";

export async function shortcut({ key, chat, until, layers, block_id, session_id, shows }) {
  key(chat, "ctrl+.");
    const dashboard = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing dashboard");
    const board = { session: session_id, block: dashboard.block_id };
    await shows(board, "Retry cap");
    key(board, "esc");
    await until(() => layers().length === 1, () => "Agents still open");
}

export async function terminal({ shell, thread, panel, shows, run, key, slash, until, layers, home }) {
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
  assert(!existsSync(home + "/browser-started"));
  console.log("One dashboard grouped threads by status and project at wide and narrow sizes without a browser");
}
