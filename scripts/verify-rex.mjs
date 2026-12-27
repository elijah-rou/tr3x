#!/usr/bin/env bun
import assert from "node:assert/strict";
import { existsSync, mkdirSync, rmSync, writeFileSync, readdirSync } from "node:fs";
import { fixture, fakeT3, home } from "./rex-fixture.mjs";
import { exerciseClient } from "./rex-app.mjs";

const checks = new Map();
for (const file of readdirSync(import.meta.dir + "/rex").sort()) {
  if (file.endsWith(".mjs")) checks.set(file.slice(0, -4), await import("./rex/" + file));
}
assert(checks.size, "Missing Rex exercises");
const has = name => checks.has(name);
const { binary, rex, env, socket, run, open, submit, shows, until, commands, unexpected } = fixture;

async function exercise(server) {
  console.log("Testing " + [...checks.keys()].join(", "));
  const chat = open("chat", "studio/coast", "--passive");
  await shows(chat, "Bounded retries");
  const layers = () => JSON.parse(run("block", "ls", "-s", chat.session, "--json")).blocks;
  async function slash(command) {
    submit(chat, command);
    const layer = await until(() => layers().find(b => b.block_id !== chat.block), () => "No layer for " + command);
    return { session: chat.session, block: layer.block_id };
  }
  const ctx = { ...fixture, server, checks, has, chat, layers, slash };
  const palette = (chat, layers, installation = null) => exerciseClient({ ...ctx, chat, layers, installation });
  await palette(chat, layers);
  for (const test of checks.values()) await test.terminal?.(ctx);
  assert.equal(commands.length, has("controls") ? 2 : 0);
  assert.deepEqual(unexpected, []);
  assert(!existsSync(home + "/browser-started"));
  for (const name of ["questions", "install", "settings"]) await checks.get(name)?.after({ ...ctx, palette });
  assert.deepEqual(unexpected, []);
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
  await exercise(t3);
} finally {
  if (host) {
    host.kill();
    await host.exited;
  }
  t3?.stop(true);
  rmSync(home, { recursive: true, force: true });
}
