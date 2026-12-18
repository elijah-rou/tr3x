import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readlinkSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";

export async function after({ home, env, shell, thread, binary, rex, run, until, shows, key, palette, commands, has }) {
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
    assert(before.actions.some(a => a.name === "t3_inbox"));
    assert.equal(before.actions.some(a => a.name === "t3_controls"), has("controls"));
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
    assert(after.actions.some(a => a.name === "t3_preview_inbox"));
    for (const name of ["controls", "commands", "copy", "inspect", "settings", "agents"]) {
      assert.equal(after.actions.some(a => a.name === "t3_preview_" + name), has(name), name);
    }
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
      await shows(chat, has("commands") ? "Ctrl+Shift+P Commands" : "Bounded retries");
      checkSessions();
    }
    await palette(chat, layers, true);
    assert.equal(readFileSync(ordinary, "utf8"), settings);
    const width = JSON.parse(readFileSync(home + "/config/tr3x-preview/settings.json")).chatWidth;
    assert.equal(width, has("settings") ? "wide" : "full");
    assert(!existsSync(preview + "/settings-access.json"));
    if (has("settings")) assert.match(await cli(exe, "settings-access"), /read only/);
    if (has("controls")) {
      run("send", "--submit", "-b", chat.block, "/controls");
      const panel = await until(() => layers().find(b => b.block_id !== chat.block), () => "Missing Preview controls");
      await shows({block: panel.block_id}, "Settle thread");
      key({block: panel.block_id}, "esc");
    }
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
