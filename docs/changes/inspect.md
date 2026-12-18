# Inspect a turn

Press Ctrl+Shift+I or enter `/inspect`. Search tool calls and saved changes
for the current thread. Press C in the detail view to copy it. A turn diff
compares T3 checkpoints, even if the working tree has changed since then.

## Check in Rex

Look for command text first and the turn number on the right. Choose a turn
diff in a native picker and press Esc without clicking. Check the diff closes
and Reply regains focus. In the floating terminal picker Esc returns to the
list first. Narrow the pane and check wrapping and the copied text.

![Saved changes and commands in the native Inspect picker](../assets/turns.png)

![Turn diff for the retry limit in Rex on macOS](../assets/inspect.png)
