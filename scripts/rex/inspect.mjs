import assert from "node:assert/strict";
import { existsSync } from "node:fs";

export function checkPrompt({ prompt }) {
  if (prompt.title === "Inspect turns") {
    const diff = prompt.items.find(row => row.title === "Turn diff");
    assert.equal(diff.detail, "Checkpoint 0 → 1");
    assert.equal(diff.subtitle, undefined);
    assert.equal(prompt.items.find(row => row.title === "cargo test --lib")?.detail, "Turn 1");
  }
}

export async function shortcut({ key, chat, pick }) {
  key(chat, "ctrl+shift+i");
  await pick("Turn diff", false, "Inspect turns");
}

export async function native({ run, block_id, pick }) {
  run("send", "--submit", "-b", block_id, "/inspect");
  await pick("Turn diff", false);
}

export async function select({ action, pick, response, layers, ranges, run, block_id, session_id, request, shows, until, inspectWindow }) {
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
  console.log("One Escape closed the selected patch and restored Reply after a delayed focus change");
}

export async function terminal({ panel, shows, key, clipboard, diff, ranges, run, home }) {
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
  key(inspect, "v");
  await shows(inspect, "+n.min(64)");
  assert.equal(JSON.parse(run("block", "ls", "-s", inspect.session, "--json")).blocks.length, 1);
  assert(!existsSync(home + "/browser-started"));
}
