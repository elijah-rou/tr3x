# Compare named installs in Rex

[Give a build a name](../hosting.md#named-installs) to compare it with the
regular release on the same threads. The name determines its executable,
session label, action names and local state.

This Mac capture shows the regular install alongside one named `preview`.

![T3 Code and T3 Code · Preview together in Rex on macOS](../assets/installs.png)

## Check in Rex

1. On a test host, record the regular session’s shortcuts and chat width.
   Leave an unsent draft in Reply.
2. Run `target/release/tr3x install --name dev`. Open **T3 Code · Dev**
   and check the same thread appears with an empty Reply box.
3. Change the development copy’s width. Reload Rex and verify both widths,
   the regular draft and the original shortcuts.
4. Close the development tab. Check the thread remains open in the regular
   session. Run `~/.local/bin/tr3x-dev uninstall` and verify only the
   development copy disappears.
