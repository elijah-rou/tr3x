import assert from "node:assert/strict";
import { existsSync } from "node:fs";

export async function native({ run, block_id, until, performed, layers, home, preview }) {
  const address = "https://example.invalid/example?a=1&b=2";
  run("send", "--submit", "-b", block_id, "/browse " + address);
  const open = await until(() => performed.shift(), () => "Missing Rex link handoff\n" + run("capture", "--trim", "-b", block_id));
  assert.equal(open.action, "client.url.open");
  assert.equal(open.args.url, address);
  assert.equal(layers().length, 1);
  assert(!existsSync(home + "/browser-started"));
  if (!preview) console.log("Open handed the exact link to the Rex client owning the chat");
}
