import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readlinkSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { fixture } from "../rex-fixture.mjs";

fixture.env.TR3X_RELEASES = "file://" + fixture.home + "/release.json";

async function newThreadUpdates({ home, binary, run, until, shows, commands, unexpected }, stable, dev) {
  const regular = home + "/.local/bin/tr3x";
  copyFileSync(binary, regular);
  writeFileSync(home + "/tailscale", "#!/bin/sh\nexit 1\n", { mode: 0o700 });
  const archive = process.platform === "darwin" ? "tr3x-macos-universal" :
    process.arch === "arm64" ? "tr3x-linux-aarch64" : "tr3x-linux-x86_64";
  writeFileSync(home + "/release.json", JSON.stringify({
    tag_name: "v99.0.0",
    assets: [".tar.gz", ".tar.gz.sha256"].map(ext => ({
      name: archive + ext, browser_download_url: "file://" + home + "/unused",
    })),
  }));
  const count = commands.length;
  for (const exe of [regular, dev]) {
    const result = JSON.parse(run("new", "--json", "--shell=none", "--keep-open", "--",
      exe, "--set-env", "TR3X_STATE_DIR=" + stable, "new", "--project", "atlas", "--welcome"));
    const session = result.session_id;
    const pane = { session, block: result.initial_windows[0].block_ids[0] };
    const layers = () => JSON.parse(run("block", "ls", "-s", session, "--json")).blocks;
    await shows(pane, "Ask anything");
    if (exe === dev) {
      const args = { columns: 38, rows: 10, cell_width_px: 8, cell_height_px: 16 };
      run("api", "call", "-s", session, "com.superlogical.terminal.resize", JSON.stringify({ block_id: pane.block, args }));
    }
    run("send", "-b", pane.block, "/update");
    await shows(pane, exe === regular ? "Update tr3x, T3 and Rex" : "Manual update");
    run("send-key", "-s", session, "enter");
    if (exe === regular) {
      const layer = await until(() => layers().find(b => b.block_id !== pane.block), () => "Missing Updates window");
      const updates = { session, block: layer.block_id };
      await shows(updates, "Enter updates");
      await shows(updates, "99.0.0");
      await shows(updates, "T3 0.1.17");
      assert.equal(unexpected.shift(), "server.getNpmRelease");
      run("send-key", "-s", session, "esc");
      await until(() => layers().length === 1, () => "Updates is still open");
    } else {
      await shows(pane, "tr3x install --name dev");
      await shows(pane, "Rex host");
      assert.equal(layers().length, 1);
    }
    await shows(pane, "Ask anything");
    run("send", "-s", session, "First draft");
    await shows(pane, "First draft");
    assert.equal(commands.length, count);
    assert.deepEqual(unexpected, []);
    run("kill", session);
  }
  console.log("New Thread handled /update locally and kept the composer ready in regular and named installs");
}

export async function after(ctx) {
  const { home, env, shell, thread, binary, rex, run, submit, until, shows, key, palette, commands, has } = ctx;
  const stable = home + "/regular";
  const dev = stable + ".dev";
  const exe = home + "/.local/bin/tr3x-dev";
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
  let second = false;
  const other = home + "/.local/bin/tr3x-dev2";
  try {
    const window = await until(() => active(stable), () => "Missing regular session");
    const id = group(stable).sessionId;
    run("config", "reload");
    const before = map();
    const credentials = readFileSync(stable + "/credentials.json");
    assert(before.actions.some(a => a.name === "t3_inbox"));
    assert.equal(before.actions.some(a => a.name === "t3_controls"), has("controls"));
    for (const file of ["tr3x-candidate", "tr3x-linux-x86_64"]) {
      const download = home + "/" + file;
      copyFileSync(binary, download);
      assert((await cli(download, "lua")).includes(`local STATE = "${stable}"`));
    }
    const alias = home + "/alias";
    mkdirSync(alias + ".dev");
    symlinkSync(alias + ".dev", alias);
    local.TR3X_STATE_DIR = alias;
    await assert.rejects(cli(binary, "install", "--name", "dev"), /separate state/);
    local.TR3X_STATE_DIR = stable;
    for (const name of ["", "../main", "a/b", "A", "0", "bad_name", "x".repeat(25)]) {
      await assert.rejects(cli(binary, "install", "--name=" + name), /lowercase letters/);
    }
    local.REX_CONFIG = dir + "/other.lua";
    await assert.rejects(cli(binary, "install", "--name", "dev"), /different config/);
    delete local.REX_CONFIG;
    const module = dir + "/tr3x_dev.lua";
    symlinkSync(dir + "/tr3x.lua", module);
    await assert.rejects(cli(binary, "install", "--name", "dev"), /Refusing to replace/);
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
    await assert.rejects(cli(binary, "install", "--name", "dev"), /refused reload/);
    assert.equal(readFileSync(config, "utf8"), original);
    assert(!existsSync(module) && !existsSync(exe));
    assert.deepEqual(map().actions, before.actions);
    assert.deepEqual(sessions("T3 Code"), [id]);
    local.TR3X_REX = rex;
    console.log("Dev refused a linked file and restored the original installation after a failed reload");
    await cli(binary, "install", "--name", "dev");
    installed = true;
    const testWindow = await until(() => active(dev), () => "Missing dev thread");
    const testId = group(dev).sessionId;
    assert.notEqual(id, testId);
    assert.notEqual(window.windowId, testWindow.windowId);
    const checkSessions = () => {
      assert.deepEqual(sessions("T3 Code"), [id]);
      assert.deepEqual(sessions("T3 Code · Dev"), [testId]);
      assert.equal(group(stable).windows["studio/coast"].windowId, window.windowId);
    };
    checkSessions();
    const after = map();
    assert.deepEqual(after.bindings, before.bindings);
    assert.deepEqual(after.actions.filter(a => !a.name.startsWith("t3_dev_")), before.actions);
    assert(after.actions.some(a => a.name === "t3_dev_inbox"));
    for (const name of ["controls", "commands", "copy", "inspect", "settings", "agents"]) {
      assert.equal(after.actions.some(a => a.name === "t3_dev_" + name), has(name), name);
    }
    assert(!after.actions.some(a => a.name === "t3_dev_visual"));
    assert(!after.actions.some(a => a.name === "t3_dev_update"));
    assert(!existsSync(dev + "/credentials.json"));
    await cli(exe, "width", "full");
    assert.equal(JSON.parse(readFileSync(home + "/config/tr3x-dev/settings.json")).chatWidth, "full");
    assert.match(await cli(exe, "updates"), /manual.*install --name dev/i);
    await assert.rejects(cli(exe, "updates", "auto"), /install --name dev/);
    await assert.rejects(cli(exe, "update"), /install --name dev/);
    assert.match(await cli(exe, "doctor"), /Dev/);
    await newThreadUpdates(ctx, stable, exe);
    assert.equal(readFileSync(ordinary, "utf8"), settings);
    run("config", "reload");
    await cli(binary, "install", "--name", "dev");
    checkSessions();
    const view = JSON.parse(run("session", "inspect", testId, "--json"));
    const layer = view.windows.find(w => w.window_id === testWindow.windowId).layers[0];
    const chat = { session: testId, block: layer.blocks[0].block_id };
    await shows(chat, "Bounded retries");
    submit(chat, "/update");
    await shows(chat, "tr3x install --name dev");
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
      await until(() => program() === exe, () => "Reply did not refresh after replacing Dev");
      await shows(chat, has("commands") ? "Ctrl+Shift+P Commands" : "Bounded retries");
      checkSessions();
    }
    await palette(chat, layers, "dev");
    assert.equal(readFileSync(ordinary, "utf8"), settings);
    const width = JSON.parse(readFileSync(home + "/config/tr3x-dev/settings.json")).chatWidth;
    assert.equal(width, has("settings") ? "wide" : "full");
    assert(!existsSync(dev + "/settings-access.json"));
    if (has("settings")) assert.match(await cli(exe, "settings-access"), /read only/);
    if (has("controls")) {
      submit(chat, "/controls");
      const panel = await until(() => layers().find(b => b.block_id !== chat.block), () => "Missing Dev controls");
      await shows({block: panel.block_id}, "Settle thread");
      key({block: panel.block_id}, "esc");
    }
    await cli(binary, "install", "--name", "dev2");
    second = true;
    const secondWindow = await until(() => active(stable + ".dev2"), () => "Missing second development copy");
    const secondId = group(stable + ".dev2").sessionId;
    assert.notEqual(secondId, testId);
    assert.notEqual(secondId, id);
    assert.notEqual(secondWindow.windowId, testWindow.windowId);
    assert.deepEqual(sessions("T3 Code · Dev2"), [secondId]);
    assert(map().actions.some(a => a.name === "t3_dev2_inbox"));
    assert.match(await cli(other, "doctor"), /T3 Code · Dev2/);
    assert(!existsSync(home + "/config/tr3x-dev2/settings.json"));
    checkSessions();
    const count = commands.length;
    run("window", "close", "-s", testId, testWindow.windowId);
    await until(() => group(dev).dismissed?.["studio/coast"], () => "Dev did not hide the closed tab");
    assert.equal(commands.length, count);
    checkSessions();
    await cli(exe, "uninstall");
    installed = false;
    assert.deepEqual(sessions("T3 Code · Dev"), []);
    assert.deepEqual(sessions("T3 Code · Dev2"), [secondId]);
    assert.equal(group(stable + ".dev2").windows["studio/coast"].windowId, secondWindow.windowId);
    assert.deepEqual(map().bindings, before.bindings);
    assert(!map().actions.some(a => a.name.startsWith("t3_dev_")));
    assert(map().actions.some(a => a.name === "t3_dev2_inbox"));
    await cli(other, "uninstall");
    second = false;
    assert.deepEqual(sessions("T3 Code · Dev2"), []);
    assert(!existsSync(dir + "/tr3x_dev2.lua") && !existsSync(other));
    assert.deepEqual(sessions("T3 Code"), [id]);
    assert.equal(commands.length, count);
    assert.equal(readFileSync(config, "utf8"), original);
    assert.equal(readFileSync(dir + "/tr3x.lua", "utf8"), init);
    assert.deepEqual(readFileSync(stable + "/credentials.json"), credentials);
    assert.deepEqual(map().actions, before.actions);
    assert.deepEqual(map().bindings, before.bindings);
    assert(!existsSync(dir + "/tr3x_dev.lua") && !existsSync(exe));
    assert.equal(regular.exitCode, null);
    console.log("Two named installs coexisted, uninstalled independently and preserved shortcuts, settings, credentials and threads");
  } finally {
    if (second) await cli(other, "uninstall");
    if (installed) await cli(exe, "uninstall");
    regular.kill();
    await regular.exited;
  }
}
