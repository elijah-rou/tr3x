import assert from "node:assert/strict";

export function checkPrompt({ prompt }) {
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
}

async function dismissCopyLayer({ layers, block_id, session_id, until, shows, key, prompts }) {
  const layer = await until(() => layers().find(b => b.block_id !== block_id), () => "Missing copy layer");
  const local = { session: session_id, block: layer.block_id };
  await shows(local, "fn limit");
  key(local, "esc");
  await until(() => layers().length === 1, () => "Copy layer still open");
  assert.deepEqual(prompts, []);
}

export async function unattached(ctx) {
  const { run, session_id, block_id, prefix } = ctx;
  run("do", "-s", session_id, "-b", block_id, prefix + "copy");
  await dismissCopyLayer(ctx);
}

export async function attached({ run, session_id, block_id, prefix, home, layers, prompts }) {
  const differentState = run("do", "-s", session_id, "-b", block_id, prefix + "copy",
    "--args", JSON.stringify({ tr3x_state: home + "/other" }), "--json");
  assert.deepEqual(JSON.parse(differentState), { handled: false });
  assert.equal(layers().length, 1);
  assert.deepEqual(prompts, []);
}

export async function shortcut({ key, chat, pick }) {
  key(chat, "ctrl+shift+c");
  await pick("Bounded retries", false, "Copy");
}

export async function native({ run, block_id, pick }) {
  run("send", "--submit", "-b", block_id, "/copy");
  await pick("fn limit(n: u32) -> u32 {", false);
}

export async function select({ action, pick, response, until, layers, block_id, session_id, request, shows, inspectWindow, key, clipboard, message, code, has }) {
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
  const copy = action(has("controls") ? "controls" : "copy");
  if (has("controls")) await pick("Copy…");
  await pick("fn limit(n: u32) -> u32 {");
  await response(copy);
  const output = await until(() => layers().find(b => b.block_id !== block_id), () => "No copy receipt");
  const receipt = { session: session_id, block: output.block_id };
  await shows(receipt, "Sent to Rex clipboard");
  await clipboard(receipt, code);
  await until(() => layers().length === 1, () => "Copy receipt still open");
}

export async function multiple(ctx) {
  const { response, action, run, block_id, key, chat } = ctx;
  await response(action("copy"));
  await dismissCopyLayer(ctx);
  run("send", "--submit", "-b", block_id, "/copy");
  await dismissCopyLayer(ctx);
  key(chat, "ctrl+shift+c");
  await dismissCopyLayer(ctx);
}

export async function terminal({ slash, shows, key, until, layers, panel, clipboard, code }) {
  const picker = await slash("/copy");
  await shows(picker, "fn limit");
  key(picker, "esc");
  await until(() => layers().length === 1, () => "Copy layer still open");
  const source = panel("copy");
  await shows(source, "fn limit");
  key(source, "enter");
  await clipboard(source, code);
  console.log("Copy preserved tabs, spaces and the final newline");
}
