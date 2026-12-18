import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";

export async function exerciseClient(ctx) {
  const { chat, layers, installation, has, checks, home, thread, run, until, key, shows, commands } = ctx;
  if (![...checks.values()].some(test => test.native || test.shortcut)) return;
  const session_id = chat.session;
  const block_id = chat.block;
  const inspectWindow = () => JSON.parse(run("session", "inspect", session_id, "--json")).windows[0];
  const window = inspectWindow();
  if (!installation) writeFileSync(home + "/state.json", JSON.stringify({
    version: 2, groups: { "": { sessionId: session_id, windows: {
      "studio/coast": { windowId: window.window_id, label: thread.title },
    } } },
  }));
  const prefix = installation ? `t3_${installation}_` : "t3_";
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
    for (const test of checks.values()) test.checkPrompt?.({ prompt, has });
    const item = prompt.items.find(row => row.title === label);
    assert(item, "Missing " + label + " in " + prompt.title);
    const result = choose ? { ids: [item.id] } : { cancelled: true };
    const answeredAt = performance.now();
    await response(request("client.reply", { call_id, result }));
    return answeredAt;
  }
  const before = commands.length;
  const client = { ...ctx, action, pick, session_id, block_id, inspectWindow, window, prefix, prompts, performed,
    request, response, responses, before };
  try {
    await until(() => connected.has(app), () => "Rex did not accept the test app");
    for (const test of checks.values()) await test.unattached?.(client);
    await response(request("session.attach", { session_id }));
    for (const test of checks.values()) await test.attached?.(client);
    await response(request("client.keymap", { actions: [
      {name: "client.palette.toggle", kind: "client", title: "Command Palette"},
      {name: "session.select", kind: "client", title: "Select session"},
      {name: "client.find.open", kind: "client", title: "Find"},
      {name: "client.url.open", kind: "client", title: "Open URL", args: {
        type: "object", properties: {url: {type: "string"}}, required: ["url"],
      }},
      {name: "client.quit", kind: "client", title: "Quit"},
    ] }));
    const shortcuts = [...checks.values()].filter(test => test.shortcut);
    if (shortcuts.length) {
      if (has("commands")) await shows(chat, "Ctrl+Shift+P Commands");
      key(chat, ..."unsentdraft");
      for (const test of checks.values()) await test.draft?.(client);
      key(chat, "left", "left");
      for (const test of shortcuts) {
        await test.shortcut(client);
        await shows(chat, "unsentdraft");
      }
      key(chat, "z");
      await shows(chat, "unsentdrazft");
      key(chat, "ctrl+e", "ctrl+u");
      for (const test of checks.values()) await test.completion?.(client);
      assert.deepEqual(performed, []);
      assert.equal(commands.length, before);
      if (!installation) console.log("Reply kept its draft and cursor through each shortcut");
    }
    await response(request("session.own_block", { session_id, block_ids: [block_id], mode: "take" }));
    for (const test of checks.values()) await test.native?.(client);
    assert.equal(layers().length, 1);
    assert.equal(commands.length, before);
    if (installation) {
      console.log("Named actions reached the correct session");
      return;
    }
    assert.equal(before, 0);
    for (const test of checks.values()) await test.select?.(client);
    for (const test of checks.values()) await test.confirm?.(client);
    const other = connect("Second device");
    try {
      await until(() => connected.has(other), () => "Rex did not accept the second app");
      for (const test of checks.values()) await test.multiple?.(client);
      assert.deepEqual(prompts, []);
      assert.deepEqual(performed, []);
      if (shortcuts.length) console.log("With two apps the picker stayed over the thread without broadcasting");
    } finally {
      other.close();
    }
  } finally {
    app.close();
  }
}
