# Contributing

## Build and test

Needs Rust (stable), a Mac or Linux machine, Rex and T3 Code.

```sh
cargo build --release -p tr3x
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

With Actions enabled, CI runs the last three on pull requests. Tests use a fake T3
server, so they don't need T3 running.

## Exercise the Rex panels

After the release build, run the following from the repository root with a recent Rex
CLI and [Bun](https://bun.sh) 1.3.13 or later. You can pass a binary path as the first argument.
Set `TR3X_REX` if the CLI is outside PATH and the usual Mac app locations.

```sh
bun scripts/verify-rex.mjs
```

Expect nineteen results and exit status zero. The check loads the build’s Lua actions
with sync disabled on a disposable Rex server. A simulated Rex app connects over
a private Unix socket. It exercises actions from Reply, the app and `rex do`,
checks isolation between tr3x installations, copies a block, searches a long
message in the expanded preview and tries to settle a thread that just
started running. Ctrl+Shift+P searches T3 commands even when the app
advertises Rex actions. The check opens Settings, Inspect and Agents,
verifies the shortcut hints and tries the direct keys with a draft and the
cursor mid-word. It also opens search while slash completions are visible.
In Controls, the check looks for the selected model, linked pull request and
shortcuts, including a model held for the next message. It checks that
command text leads the Inspect row and that Settings marks the current
value once.

In a thread waiting for two answers, the check compares the complete question
with the text above the choices at normal width and across pages at 38 × 10.
It sends Tab through both choices and back to a draft with the cursor mid-word,
then uses Shift+Tab on the second question. It verifies the exact answers sent
together and checks that ordinary Tab in a separate thread opens Model.

In Preview, command search opens a new tab and asks the same app to select it.
Open must send a URL to the client owning the pane. The check reproduces the
Mac app returning focus to Reply 230 ms after a picker choice, then sends Esc through Rex to
check that the saved diff gets the key. An app without the
session and a second app check that the list stays in the thread.
The exercise opens Settings from Reply and Controls, cancels a change,
rejects an outdated confirmation and verifies the exact single-field patch.
It checks local edits in the panel, read-only access in Preview and a
disposable settings-only connection. A fake T3 CLI records which session
is revoked. The original pairing must stay byte-for-byte identical.
The check also covers Reply, clipboard bytes, cancelling Archive, the settlement
target, checkpoint range, agent details and a dashboard grouped by status and
project. It changes the viewport from desktop to phone width and checks both
the legacy alias and the absence of a browser launch. It then installs
Preview alongside a regular sync in the same disposable Rex, checks a refused
symlink and failed reload, opens native pickers, and verifies that reloading
and uninstalling preserve the regular session, shortcuts and pairings. On
Linux, it replaces the running build and checks that Reply refreshes after a
draft clears. Closing a Preview tab must leave the T3 thread alone. The
exercise uses fictional T3 data on loopback and no provider.

For a device check, use the [demo data](#screenshots-without-your-own-threads) below.
To test the native pickers, load this build’s actions on the test Rex server
with the same tr3x state directory as the demo. With one app connected, type
`draft`, move left twice and press Ctrl+G. Check that **T3 Commands** appears
once in the heading and that no action or navigation row starts with `T3 `.
Search for `settings`, open it and cancel. Repeat with Ctrl+Shift+P and
`inspect`. Check the shortcut hints. Confirm that the T3 list contains no Rex
commands and that Cmd+Shift+P still opens Rex’s palette. Try Ctrl+Comma,
Ctrl+Shift+I, Ctrl+Shift+C, Ctrl+Period and Ctrl+D. Dismiss each view without
taking an action. Type `z` and check for `drazft` in Reply. Clear the draft,
open Ctrl+D again, then try `/copy`, `/controls`, `/settings` and `/inspect`.
In Controls check that the right column has only shortcuts, the selected
model and any linked pull request. Check that shortcut hints stay whole in
a narrow panel. In Inspect, look for the command or file first and the turn
number on the right in the native picker. Check that the floating panel
groups tools under their turn.
In Settings check the machine name, scope and current values. On a disposable
machine with write access, select a different T3 preference and verify that
Cancel is first and the old and new values are visible. Cancel the change.
Check Preview’s display preferences separately from the regular session.
Check for Rex’s own picker and room to type the filter even on a long thread
title. On Mac, Esc clears the filter and another Esc returns to Reply. Try the
corresponding actions in ⌘⇧P if the app lists them. Choose a saved turn diff.
Without clicking, press Esc once and verify the diff closes and Reply has focus.
With a second app connected, check that the copy list opens over the thread
and the other app gets no prompt. Ctrl+Shift+P should search T3 commands
in the same kind of panel. Check that `settings` and `t3 settings` both open
Settings and that `t3 inspect` opens the turn list.
In the floating inspector Esc should return to the list first.

In Rex, open `/copy` and check that messages start with their actual text and
show a person or star icon. Choose **Expand preview…**, search for a word near
the end of a long message and check the match is visible. Scroll with Page Up. Copy a block and
paste it into a disposable editor. Check that the active
device gets the text. Use `/agents` to open a thread and confirm focus moves on that
device. Filter the dashboard by status and project, then narrow the window
and scroll to a different project. Verify that the project and status stay
above the selection. Choose a turn diff in `/inspect`, check wrapping and
copy the text with C.

## Run your build beside an installed one

```sh
TR3X_STATE_DIR=/tmp/tr3x-dev scripts/dev-restart
```

That builds, then starts a sync of your build with its own state, in a session called
**t3x-dev**. Its panes never mark a thread visited, so the installed sync carries on as before.
Pair machines into that state with `TR3X_STATE_DIR=/tmp/tr3x-dev tr3x pair`.
[How it works](docs/how-it-works.md#development) has more.

It finds Rex the way tr3x does: `TR3X_REX`, then `rex` on `PATH` (the usual case on Linux), then
the Mac app's copy. It stops before it builds, closes or deletes anything when there is none.

## Dependency advisories

`cargo audit` reports no vulnerabilities. It does warn that `bincode` 1.3.3 is unmaintained
(RUSTSEC-2025-0141): it comes in through `syntect` 5.3.0, the syntax highlighter, which uses it
to load its bundled syntaxes. That's maintenance debt, not a known flaw in how tr3x uses it; it
goes when syntect moves off bincode 1. Update locked dependencies one at a time, so a fix like
Tokio's 1.53.3 (RUSTSEC-2026-0386) is a two-line change to `Cargo.lock`.

## T3 moves fast

`tr3x/t3-surface.json` records what the T3 build tr3x was made against offers: capabilities,
commands and RPC methods. A [daily workflow](.github/workflows/surface.yml) compares each T3
nightly with it and keeps an issue up to date with what was added or removed, and whether the
tests still pass. Check it locally with:

```sh
target/release/tr3x surface --check tr3x/t3-surface.json
```

## Releasing

Push a tag such as `v0.2.0` and `release.yml` builds each platform, checks every archive, puts
them in a draft release and publishes it only once all of them are there, so `install.sh` never
sees a half-built release. Every install picks it up within a day, on its own, so a release is a
deploy: run the build on a Mac beside an installed one first (above). Bump `version` in
`tr3x/Cargo.toml` to match the tag; the workflow stops if they differ, and the updater checks the
binary says the version its release claims.

Run the workflow by hand (Actions → release → Run workflow) to build and check the same archives
without a tag; it keeps them as a run artifact and never touches a release. A failed run leaves
at most a draft: re-run its failed jobs to retry, and the draft's files are replaced. Runs for
one tag take turns. A tag whose release is already published (a retag) keeps its notes and has
its files replaced. Each archive carries the licenses: `LICENSE`, t3client's upstream
`LICENSE-t3client`, and `THIRD-PARTY-LICENSES.txt` from `scripts/third-party-notices`, which
reads every linked crate's own license files and fails if one has none.

## Pull requests

- [Conventional commits](https://www.conventionalcommits.org): `feat:`, `fix:`, `docs:`,
  `refactor:`, `test:`, `chore:`.
- Say what changed for someone using tr3x, as the README does: plain sentences, no internals
  unless they matter.
- A change to what people see comes with a screenshot. Take it the way below.

## Screenshots without your own threads

A screenshot of your real T3 Code session shows your threads, projects, paths and machines.
Take them from a T3 of their own instead, with made-up projects:

```sh
D=$(mktemp -d); mkdir -p "$D/demo" && git -C "$D/demo" init -q
APP="/Applications/T3 Code.app"            # or "T3 Code (Nightly).app"
t3() { ELECTRON_RUN_AS_NODE=1 "$APP/Contents/MacOS/$(basename "$APP" .app)" \
  "$APP/Contents/Resources/app.asar/apps/server/dist/bin.mjs" "$@"; }

t3 serve --base-dir "$D/t3" --host 127.0.0.1 --port 3795 --no-browser &   # a second T3, on loopback
t3 project add --base-dir "$D/t3" --title demo "$D/demo"

export T3CODE_HOME="$D/t3" TR3X_STATE_DIR="$D/state" TR3X_SESSION_LABEL="T3 Code"
target/release/tr3x sync --log --no-first &                              # its own Rex session
```

Start threads in the new session with ⌘T, and let them get to the state you want to show.
Agents use your own provider logins.

1. In Rex, **File → New Window**, and pick the new session in that window's sidebar. Click
   your real session's header there to fold it away; folding is per window.
2. Find the window's number with `CGWindowListCopyWindowInfo`, and take it with
   `screencapture -o -l <number> shot.png`.
3. Look at every pixel before you commit it: the sidebar, the pane titles, paths in tool rows.

To finish, stop the sync, run `rex kill <session>`, then stop the second T3. Killing the
session closes any Rex window still showing it.
