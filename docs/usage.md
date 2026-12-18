# Using tr3x

Every key, command and setting. New to it? Start with [getting started](../README.md#getting-started).

## Keys and commands

Press **Ctrl+G** or **Ctrl+Shift+P** in Reply to search T3 Code commands.
Type `settings`, `inspect`, `copy` or `agents` and press Enter.
On Mac, **Cmd+Shift+P** opens Rex’s own command palette.

| In Reply | Shortcut | Other way |
| --- | --- | --- |
| T3 commands | Ctrl+Shift+P | Ctrl+G |
| Settings | Ctrl+Comma (`Ctrl+,`) | `/settings` |
| Inspect turns | Ctrl+Shift+I | `/inspect` |
| Copy from thread | Ctrl+Shift+C | `/copy` |
| Agent dashboard | Ctrl+Period (`Ctrl+.`) | `/agents` |
| Thread controls | Ctrl+D | `/controls` |

These shortcuts work in the focused session, including Preview. You can use
them with an empty Reply, midway through a draft or while completing a slash
command. Dismiss the picker to keep typing at the same position. Your text
and attached pictures stay in Reply. Shortcuts pause during secret entry.

To delete the character after the cursor in Reply, press Forward Delete
(Fn+Delete on a Mac keyboard). Ctrl+D still deletes forward in New Thread
and Rename.

With one supported app attached and this build’s actions loaded on the Rex
server, tr3x uses [Rex’s picker](https://www.superlogical.com/rex/docs/customize/custom-ui).
The native command list also includes T3 navigation, such as New thread and
Open project. Type to filter and press Enter to choose. On Mac, Esc clears
a filter. With the filter empty, Esc closes the picker. In apps that list
server actions, you can also choose **Search T3 Commands…** in Rex’s palette.

The screenshots here show Rex terminal panes with sample data. The native
Mac picker has its own layout. The first two images show what you see when
tr3x falls back to a floating terminal panel.

![Command search in the terminal fallback](assets/commands.png)

Press **Ctrl+D** for the current thread. Read across a row to see its
shortcut, the model selected for your next message or the linked pull
request’s number and status. If T3 hasn’t reported a status yet, you’ll
see just the number.

![Thread controls in the terminal fallback](assets/controls.png)

Rex sends picker prompts to every connected app. When tr3x sees another app,
it keeps these lists in a floating panel over the thread. Anyone viewing that
session can see the panel. This panel also accepts searches like `t3 settings`.
Reply uses the same panel for older clients, long lists and servers without
matching tr3x actions. A `rex do` action uses a
picker only when the sole app is attached to the target session.

| | |
|---|---|
| Empty session | With no open threads you get a **New Thread** tab with the keys that matter. With no projects in T3 yet, it opens on a folder to add as one. If T3 Code isn't running, the tab says so and carries on once it is. |
| New thread | ⌘T or + in the T3 Code session, or ⌃⌘N anywhere. Type the first message; the chips under it pick the project, model, effort, access, and Local or New worktree and its base branch. **Add folder…** in the project chip adds a project: type a path, Tab completes it. Tab moves to the chips, Enter or a click opens one, typing filters. Enter sends. The tab becomes the thread's. |
| Reply | Type in Reply, Enter to send. One chip under it shows the model, effort and access, and beside it any provider usage limits at 20% remaining or less, yellow at 20% and red at 10%. A message to a running thread steers it or queues behind it, as T3's Follow-up behavior setting says; ⌘Enter does the other for one message, as in T3. Shift+Enter, Alt+Enter or Ctrl+J for a new line; Reply grows with the text, up to 8 lines or 35% of the window, and shrinks back once sent. Typing in the conversation moves you to Reply. A send that fails puts your text and pictures back; if you've started something new by then, they wait under a red **Unsent message** line and ⌃R brings them back ahead of it. With T3's prompt suggestions on (T3 0.1.12 or later), the empty input shows a dimmed guess at your next message after a finished turn; Tab takes it, Esc puts it away, typing hides it. |
| Typing keys | As in Claude Code and Codex: Esc twice clears the input and its pictures, and ⌘Z brings the text back; Esc on an empty input stops a running thread; ↑ at the start brings back what you sent before, ↓ goes forward again and back to what you'd typed. As in any Mac text field: ↑ ↓ and ⌘← ⌘→ by the rows on screen, ⌥← ⌥→ by word, ⌥↑ ⌥↓ by paragraph, ⌘↑ ⌘↓ to the start and end; ⌘⌫ ⌥⌫ ⌘⌦ ⌥⌦ delete to the row's start, a word, to the row's end, the next word; ⌘Z ⌘⇧Z undo and redo; ⌃A ⌃E ⌃B ⌃F ⌃P ⌃N ⌃H ⌃K ⌃Y ⌃T ⌃O, with ⌃U and ⌃W as in a shell. The same keys work in New Thread and Rename. |
| Command search | Press Ctrl+G or Ctrl+Shift+P in Reply and type `copy` or `inspect`. |
| Copy | Press Ctrl+Shift+C or enter `/copy`. Choose the text directly or use **Expand preview…** to [search and read full messages](#copying-text). |
| Thread controls | Press Ctrl+D in Reply, enter `/controls` or choose **Thread Controls…** in the palette. See the project, branch, model, context and current activity. Type to filter actions. Stop and Archive ask first. While work is running or a question is pending, the controls hide Settle and Archive. |
| Settings | Press Ctrl+Comma, enter `/settings` or choose **Settings…** in Thread Controls. [Choose the scope](#settings) before changing a preference. |
| Inspect turns | Press Ctrl+Shift+I, enter `/inspect` or choose **Inspect Turns…**. Filter by command, file or turn, then click or press Enter. [See the terminal fallback for the turn list](assets/turns.png). Scroll with the wheel, arrows or Page Up and Page Down. C copies the view. After a native selection, Esc returns to chat. In a floating panel, Esc returns to the list and a second Esc closes it. A turn diff compares saved T3 checkpoints, independent of the files on disk now. Only the current thread’s own history is shown. [See a saved diff in the terminal](assets/inspect.png). |
| Agent dashboard | For pane status, open the **Activity** sidebar or choose **View Activity…** in Rex on Mac. For T3 details, press Ctrl+Period, type `/agents`, choose **Agent Dashboard…** from the palette or open it from Thread Controls. The [live list](#agent-dashboard) groups threads first by activity and then by project. Type a machine, project, branch, model or title to filter. Enter shows details, including provider limits when available. Jump to a tab on this device, open T3 or inspect turns. For a completed subagent, use its parent’s tab. The list keeps recent results from settled children while their parent is open. Find Thread has older threads. |
| Pictures | Paste a picture or screenshot (⌘V), or drop an image file, into Reply. It shows as a chip above the input and goes with the next message; click its ✕, or Backspace at the start of the input, to take it off. Pictures you send show in the conversation. From another device, it needs Rex 1853 or later, which copies the picture to the machine the pane runs on. |
| Model | Click the chip under Reply or type `/model`. Tab opens the picker when there are no buttons, suggestions or completions to navigate. Use ← and → to switch between model, effort and access. The choice applies to the next message. |
| Approve | Click **Approve**, **Always** or **Decline** over the input, or Tab to them and Enter. `a`, `s` or `d` then Enter does the same. Anything else you type is a reply. **Approve**, **Approve Always** and **Decline** in the palette do the same for the thread in front of you. When it isn't waiting, Approve and Decline answer the one ⌃⌘I goes to; Always answers only the thread you're in. |
| Answer | [Read and answer the question in Reply](#questions-in-reply). From anywhere, **Answer…** (⌃⌘A) asks it in Rex’s palette for the current thread or the next one waiting. **Answer Next…** goes through everything waiting, with Skip. |
| Give a secret | When the agent asks for a login, token or code, Reply names it and the input is the secret: it shows as dots, and Enter gives it to T3, which keeps it out of the thread. **Decline** says no. |
| Another machine | `tr3x pair` finds it on your tailnet and pairs it with one confirm: through its Rex host when it's in `rex hosts` (no SSH or keys), else over SSH where `ssh <host>` already works. `tr3x pair <rex host>` names one. Otherwise, a link from T3 → Settings → Connections there works too (`tr3x pair 'https://…/pair#token=…'`). **Pair Another Machine…** in the palette does the same from any device. `tr3x envs` lists them, `tr3x env rename box studio` names one, `tr3x env forget studio` unpairs it. |
| Machine | In a new thread, the first chip picks the machine, once there's more than one. It loads that machine's projects, models and branches; **Pair…** pairs one that isn't yet. **Auto** checks paired machines at send time for the same repository and model. It follows T3's load balancing setting and weights. Pick a machine to pin it. Existing worktrees and pictures stay on the displayed machine. |
| Sessions | One **T3 Code** session for every machine, or `tr3x sessions per-machine` for a session each (**Sessions: One per Machine** in the palette). ⌃⌘I still goes to whatever needs you, on any machine. Switching moves live tabs in place with `session.transfer_window` (preserving running panes, scrollback and drafts) and falls back to reopening them on older Rex servers. Nothing is settled. |
| Status line | Under Reply: the model, effort and access; what's left of the context window, its tokens and how long the prompt cache lasts; then the machine, branch, pull request (what it changes and its checks) and what's left of each usage limit. Yellow at 20% left, red at 10%. `/status on` turns it on: two lines where they fit, one in a narrow pane (parts dropping from the right as it narrows). `/status off`, the default, keeps the model alone, with `ctx 14%` beside it once 20% or less of the context is left. `tr3x status` sets it from a terminal. |
| Reply pane | `/reply pane` in Reply, or `tr3x reply pane`, gives Reply a pane of its own under the conversation, sized to fit it; `/reply inline` puts it back. Open windows change within a few seconds. Rex's iPhone app shows each pane as a window of its own, so inline suits a phone. |
| Open in T3 | Click the thread's title at the top of the conversation. It opens T3's web app on the device you click it on, at the address T3 serves on your tailnet, or T3 Code itself when there's none. `/open` and **Open Thread in T3 Code** open T3 Code on this Mac, or open the thread on the calling remote Rex device through `rex open` (falling back to a clickable link). |
| Another device | ⌃⌘T, or **Fit to This Device** in the palette, on the device you're using. The session's panes take its size until another device does the same. |
| Open | **Open…** (⌃⌘B) lists recent links and previews. Type an address or choose a row. `/browse` opens the latest item. `/browse localhost:3000` opens a development server. Rex sends the link to your device’s browser and can forward localhost. A selected HTML file downloads to the device and opens there. |
| Documents and tools | [Leaf](https://github.com/DeepanshuMishraa/leaf) adds documents, changes, pull requests and simulators to **Open…**. They open beside the conversation. The last four Leaf panes remain available in the picker. `/diff` and `/sim` go directly to changes or a simulator. `TR3X_BROWSER=leaf` on a Mac host can also open pages in Leaf. |
| Files | `/files` or **Browse Thread Files** in the palette opens a local thread's worktree or project folder in Rex's native file browser (`com.superlogical.fs.browser`, Rex 1.1.0+) beside the thread, with keyboard navigation, file preview and drag-and-drop. |
| Pull request | **Create Pull Request** in the palette, or `/pr create` in Reply: T3 commits, pushes and opens one with the title and body it writes, as its own Create PR does, on a new branch if the thread is on the default one. **Show Pull Request** or `/pr` opens the thread's. Either way it opens in a drawer floating over the right of the thread, full height when the window is wide enough, else over nearly all of it. [sup](https://github.com/superultrainc/sup) shows it there: description, conversation, review threads, checks and files; `m` merges, `A` approves, `M` comments, `q` steps back to sup's list of your pull requests and again closes the drawer. sup is optional: a drawer that opens without it shows `gh pr view`, and Enter installs sup into `~/.local/bin`, checked against its release, and shows the pull request in it. |
| Settle | In Preview, choose **Settle thread** or enter `/settle`. Closing a Preview tab hides it only in Preview. In the regular session, close the tab. A thread that's working or waiting on you only hides until it changes. `/settle` asks T3 to settle it. If T3 refuses because it is running, **Settle Thread** in the palette can interrupt the run and retry. **Reopen Last Settled** in the palette undoes a tab closed by accident. |
| Find | **Find Thread…** in the palette lists every thread on every machine, Open, Snoozed, Settled and Archived, newest first. Typing filters. Enter brings one back to its tab, unsettling, waking or unarchiving it as needed. With a Rex app too old to ask there, it opens in a floating window instead, where ⌥Enter opens the thread in T3. |
| Project | **Open Project…** (⌃⌘O) picks a project on any machine, then its folder, one of its worktrees, or a new worktree, and opens New Thread's composer there. Needs a Rex app that can ask in its palette (API revision 17). |
| Fresh session | `/clear` starts the next message in a new provider session, in the same thread. Esc on the empty input keeps the current one. `/clear message` sends that message fresh. |
| Snooze | `/snooze 1h`, `/snooze 2h`, `/snooze tomorrow`, or **Snooze Thread…** in the palette, which offers a few and takes any time typed in. The way to put a thread away without settling it. |
| Commands | `/controls` `/settings` `/copy` `/inspect` `/agents` `/steer …` `/clear` `/settle` `/unsettle` `/snooze` `/wake` `/pin` `/unpin` `/rename` `/retitle` `/fork` `/archive` `/delete` `/stop` `/force-stop` `/model` `/effort` `/mode` `/open` `/browse` `/diff` `/sim` `/files` `/pr` `/width` `/details` `/status` `/reply` `/update` `/updates`. `/` lists these with the agent's own commands and skills; typing filters, Tab or Enter completes. `$` lists only the skills, and `@` the thread's files and folders, anywhere in a message. A command the thread's machine is too old for isn't listed. |
| Updates | tr3x checks once a day and installs its own updates; `tr3x updates notify` makes it ask first, `tr3x updates off` stops it checking. A tab picks up a new version once nothing's typed in it. When a machine's T3 is behind, Reply says `T3 update · /update`. `/update`, **Update tr3x, T3 and Rex…** in the palette, or `tr3x update` in a terminal lists what's out and installs it on Enter: the T3 Code app downloads its update and restarts to install it, asking first while threads run there (T3 picks them up again after); a machine running T3's background service updates and restarts by itself. A machine running a plain `t3 serve` is updated there. The Rex app on each Mac attached here updates last and relaunches; your tabs keep running (needs Remote Control on in Rex's settings there). `tr3x update --check` only lists. |
| Global keys in a regular installation | ⌃⌘Y copy from thread · ⌃⌘N new thread · ⌃⌘O open a project · ⌃⌘A answer what's waiting · ⌃⌘I go to the thread that needs you · ⌃⌘[ from a subagent to the thread it works for · ⌃⌘] from a thread to its subagent · ⌃⌘T fit the panes to this device · ⌃⌘B open a link, document, diff or simulator |
| Palette | Apps that show server actions list them in Rex's command palette (⌘⇧P) under **T3 Code**. To give an action a key, add a line like `rex.bind("ctrl+cmd+s", "t3_settle")` to `~/.config/rex/init.lua`. |
| Shortcuts | Shortcuts' **Run Rex Action** lists every **T3 Code** action, for Siri, a widget or a hotkey. Go to Thread That Needs You, New Thread and Find Thread… work from anywhere. The rest act on the thread in Rex's last window, and stop with "Go to a T3 thread first" when it isn't one. A Rex action takes no input, so to start a thread by voice or from a widget, use Shortcuts' **Run Command** on the host instead: `tr3x new --prompt "…"`, with **Ask for Input** or **Dictate Text** before it. It launches in the project you worked in last (`--project name` or `--folder path` to pick), with T3's defaults for it, and opens the tab. It runs on iPhone and iPad as well as the Mac, since the command runs on the host. |
| Finder | **New T3 Thread Here** in a folder's Quick Actions (or Services menu) asks what to do, then starts a thread in the project that holds that folder, or makes the folder one. `tr3x install` adds it on a Mac; give it a key in System Settings → Keyboard → Keyboard Shortcuts → Services. |

Subagents show under the thread they work for, as `↳ title`, while they work or need you. A
finished subagent's result is in its parent thread.

- A subagent's header says which thread it works for. ⌃⌘[ goes there, and ⌃⌘] goes from a thread
  to its subagent (the one that needs you, first). Each goes on the screen you pressed it on.
- A subagent you're reading keeps its tab when it finishes, until you leave it.
- Closing a thread closes its subagents' tabs. One that waits on an approval or an
  answer stays, as `↳ title · for Parent`. The same goes for a subagent of a thread that's
  settled, snoozed or archived: its request would otherwise wait, unseen.
- Closing a subagent that's only working hides it until it needs you or finishes.

## Questions in Reply

The question wraps above the choices. **Tab** moves through the options and
back to your answer, with your draft and cursor where you left them.
**Shift+Tab** goes the other way. Click an option or press Enter on it.
In the answer box, type your own answer or an option number and press Enter.

If the question is too long to fit, press **Page Up** or **Page Down**, or
click **PgUp** or **PgDn**. You can keep reading with an option selected.
In short panes, the model chip makes room for the question.

![A wrapped question and a typed answer in the Rex terminal’s Reply pane](assets/question.png)

## Copying text

The Copy picker leads with the text itself, newest first. A person marks
your messages, a star marks assistant replies, and the terminal and code
icons distinguish commands from code blocks. Code blocks appear immediately
before their original message.

Choose **Expand preview…** to search entire messages and view the selection
beside the list, or below it on a narrow screen. This view also opens when
the native picker is unavailable. Type to jump to the matching passage.
Move between results with ↑ and ↓. Read longer text with Page Up, Page Down,
Home or End. Click a list entry or press Enter to copy. Esc cancels.

![Expanded Copy with the full message beside the results in the terminal](assets/copy.png)

Messages keep their original Markdown. Code keeps its indentation, trailing
spaces and final newline from the Markdown parser. A single copy can be up
to 1 MiB. For a selection already on screen, use Rex’s **Enter Copy Mode**.

## Settings

Press Ctrl+Comma in Reply, search for `settings` with Ctrl+G or choose **Settings…**
from thread controls. The opening menu shows the current model, machine and access
to shared preferences. Type to filter a list. Choose a value marked **Current**
to go back without saving.

| Choose | What it affects |
| --- | --- |
| **Thread** | Model, effort when supported, and access for this T3 thread. During a turn, access is locked and model or effort choices wait for the next message in this installation. |
| **T3 Code** | Shared preferences on the named T3 server. You can review the default model for new threads, prompt suggestions, response display, auto-settle interval, worktree defaults, provider updates, wake behavior and background activity when supported. |
| **TR3X** or **TR3X Preview** | Chat width, status line, finished turns, Reply layout, idle tabs and updates for this installation. Preview updates are manual. Parked threads remain accessible from Find Thread. |
| **Connections** | The active machine and other machines known to this installation. Open a thread on another machine to use its settings. |

A shared change shows the previous and proposed values. **Cancel** is selected
first. Choose **Apply to** followed by the machine name to save. Background
activity also controls automatic Git fetch and provider check intervals.
If another client changes the setting while the menu is open, reopen the menu.
Desktop-only preferences like the T3 app theme remain in that app.

If **T3 Code** says **Read only**, the host owner can
[authorize shared changes](hosting.md#allow-shared-t3-settings).
Thread and display controls work independently. The bare `/settings` opens
the menu. Commands with arguments still go to the provider.

## Agent dashboard

Open **Agent Dashboard…** or enter `/agents`. Requests that need an answer
come first. Within each status, projects are alphabetical and the newest
activity appears first in each project. A project on two machines has
separate headings. The branch, provider and model appear as space allows.

Type a few words together, like `working atlas`, to narrow the list.
Use ↑ and ↓ or the wheel to move. Enter opens a thread’s details. Esc
returns to your filtered list. The earlier `/visual` shortcut opens this
same dashboard.

![The terminal dashboard grouped by status and project across two machines](assets/agents.png)

## Tabs

Every tab is a process, a pseudo-terminal and a connection to T3, and by default every open
thread has one. If you leave threads open, a tab budget keeps the session to what matters: a
thread that needs you, works or is pinned always has its tab, and of the rest, the threads with
nothing to say, only the most recently active keep theirs. The others are parked: still open in
T3, untouched, with no tab. **Find Thread…** (⌘⇧P) lists them and brings any one back, and it
keeps its tab until you close it. A parked thread gets its tab back on its own once it needs you
or works.

| To | Run |
|---|---|
| See the budget | `tr3x tabs` |
| Tabs for the 15 most recently active threads (busy ones always keep theirs) | `tr3x tabs 15` |
| Only those active in the last two days | `tr3x tabs idle 2d` (`m`, `h`, `d`, `w`), or `idle off` |
| Both at once | `tr3x tabs 15 idle 2d` |
| A tab for every open thread again | `tr3x tabs default` |

The settings are `openTabs` and `openTabsIdle` in `~/.config/tr3x/settings.json`.

## Chat width

The conversation, Reply and the new-thread composer share one centred column, like T3's chat
lane. It follows T3 Code's **Chat width** setting, so it works as installed:

| T3 setting | T3 lane | tr3x column |
|---|---|---|
| Comfortable (default) | 46rem | 96 columns |
| Wide | 72rem | 150 columns |
| Full | the window | the pane, 2 columns clear each side |

46rem of T3's sans holds about 92 to 100 characters a line, so 96 sits in that range. Wide keeps
T3's 72/46 ratio. A pane narrower than the column uses its full width.

To differ from T3: `/width wide` in Reply, or `tr3x width comfortable|wide|full|N` (a number is
a column count). `/width t3` goes back to following T3.

## Known limits

- **One click to settle, not two.** Rex has no API for context-menu items or buttons on a tab,
  so closing the tab is the click. Sync notices within 5 seconds. On Rex Mac 1.0.2-preview.2 and
  later, Rex's *Confirm before closing: Automatic* setting may ask before closing a tab whose
  process is still running (such as a `done` thread); set it to *Never* in Rex settings if you
  prefer single-click settling.
- **Resizing reprints.** The conversation reprints when its size changes, so scrollback
  position resets on resize, including when Reply grows for a longer message.
- **Rex keeps some keys.** ⌘Enter never reaches a pane (Find Thread uses ⌥Enter). Rex turns
  ⌘← ⌘→ and ⌘⌫ into Ctrl+A, Ctrl+E and Ctrl+U on the way, which do the same.
- **Pictures** need kitty graphics (Rex has it). An agent's picture draws when its Markdown
  names a file by absolute or `~/` path; URLs, relative paths and pictures in tables don't. HTML snapshots need a headless Chromium;
  without one an embed is a titled link.
- **One size at a time.** Rex sizes a pane to one device. The others show that size, cut off
  if theirs is smaller, until one of them presses ⌃⌘T (Fit to This Device) or switches to the
  tab. Clicking back into a tab a device already shows doesn't take it over.
- **Offline machines.** A machine out of reach keeps its tabs where they are, marked
  `(offline)` after 30 seconds. Its conversation says so and Reply keeps what you type until it
  answers again. Nothing is settled or closed for a machine sync can't see.
- **Other machines' files.** Pictures an agent names come from that machine's T3, but HTML
  snapshots need the attachment on this Mac, so on another machine an embed is a titled link. Add folder adds folders on this Mac only.
- **Pull requests on GitHub.** sup reads GitHub with the host's `gh` login, whichever machine
  the thread runs on. T3 makes the pull request with its own login there.
- **Tailscale for other machines.** Finding and pairing machines goes over your tailnet. Without
  Tailscale, pair through a Rex host, SSH or a link. Pairings renew on their own; one made before tr3x asked
  for `access:write` renews the old way, so a linked machine from then needs one more link. A machine joined with `curl …/join | sh`
  (before 0.1.3) pairs again through its Rex host, SSH or a link.
- **Moving targets.** Works with T3 Code 0.1.6 and its nightlies (orchestration
  protocol 2), and Rex Beta 0.1.0 (1642), API revision 7.

More in [how it works](how-it-works.md).
