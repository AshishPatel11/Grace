# Grace

A light terminal for running Claude Code on Windows. Built because Warp was eating the PC.

Named after the **Sites of Grace** in Elden Ring, where you rest, level up and find your way, and
**Grace Hopper**, who wrote the first compiler and found the first computer bug. It was called
PulseTerm before. On its first start, Grace moves PulseTerm's settings, saved tabs and Whisper
download over by itself, and it still answers on PulseTerm's pipe, so ClaudeSnap keeps working.

**Measured on this laptop (2026-11-03, idle):**

| | RAM | CPU (one core) |
|---|---|---|
| Warp | 453 MB | 12.2% |
| Grace | 58 MB | 1.1% (cursor blinking, window focused) |

Why it is lighter: it starts no background processes. Warp starts a new PowerShell
about once a second just to show the git branch. Grace only draws when something changes.

## Start it

- Press the Windows key, type **Grace**, press Enter.
- Or run `%LOCALAPPDATA%\Programs\Grace\grace.exe`.
- Starting it again opens a new tab in the same window (only one window).

## What it does

- **Instant typing in Claude's own input line.** In a long chat Claude sometimes stalls before it
  draws a typed letter (measured on a 93 MB chat: usually about 30 ms, but up to 671 ms). Grace
  draws each letter at the cursor right away, and Claude's own drawing replaces it a moment later
  (same letter, same place, so you see no change). It only guesses plain letters, space and Backspace
  at the end of your text. Enter, arrows, Tab, Ctrl keys, paste and clicks show Claude's real screen
  at once. Tested by pausing Claude: "hello world" (with two Backspaces) showed while Claude was
  frozen, and Claude's text matched exactly afterwards.
- **Toolbar under every Claude tab** (like Warp's):
  - **Push to talk: hold Right Alt**, talk, let go. The words are typed into Claude's input line
    (or into Rich input when it is open) about a second after you let go. No Windows popup, nothing
    to click. A quick tap (under 0.3 s) types nothing, and Right Alt + another key (AltGr+E = é)
    still types that letter.
  - **Mic button** (or Ctrl+Shift+M): the same, but click to start and click again (or Esc) to stop.
    The button is red while it records.
  - The speech engine is **Whisper**, an AI speech model that runs on this PC (whisper.cpp): good
    with noisy mics and accents, and your voice never leaves the PC. A small voice detector (Silero
    VAD) cuts out the parts with no speech, so room noise is not turned into words.
  - **First start on a PC:** Grace downloads what Whisper needs, about 160 MB, into
    `%LOCALAPPDATA%\Grace\whisper` (took 20 s here). Every file is checked against a fixed SHA-256
    fingerprint, the same ones GitHub and Hugging Face list, so a broken or changed download is never
    used. Pressing the mic during the download shows how far it is.
  - Measured on an Intel i5-12400F: 7 s of speech turned into text in 1.2 s ("Please list all the
    files in this folder, then show me the biggest one." word for word, with punctuation).
  - Why not Windows' own speech engines: on this PC the one apps may use heard nothing at all (Win+H
    uses a newer one that apps cannot call), and the old offline one turned room noise into words.
    They are still there as settings (`voice_engine`).
  - **Rich input** (Ctrl+Shift+I): opens a Word-like typing box for that tab. Off by default.
    It edits like Word: click to put the cursor, drag / double-click / triple-click to select,
    Shift+arrows, Ctrl+arrows (word by word), Ctrl+Backspace, Ctrl+A, Ctrl+C / X / V, Ctrl+Z / Ctrl+Y,
    Home / End, Shift+Enter for a new line, Enter or the round button sends. Ctrl+Up / Ctrl+Down bring back messages
    you sent from the box.
    - When the box is empty, Enter, arrows, Tab and Backspace go to Claude, so Claude's own menus work.
    - Esc, Shift+Tab, PgUp/PgDn and Alt+keys (Alt+V = paste a picture) always go to Claude.
    - Typing `/` in an empty box sends it straight to Claude, so Claude's command list shows.
      Enter runs the command; Esc cancels it and clears it from Claude's prompt.
    - While Claude asks you something (a permission, a choice), every key goes to Claude.
- **Find any old chat** (Ctrl+Shift+P, or the ⌄ next to + > Find an old chat). A search box
  over every Claude chat on this PC, in every project, not only the open tabs. Type a few words;
  chats with the words in their title come first, then the ones where you or Claude wrote them
  (with the words around them). Enter opens the chat as a sleeping tab (0 MB) in its own folder;
  press Enter there to continue it. A chat that is already a tab is just shown.
  - The first search reads all the chat logs in the background (measured: 51 chats, 887 MB, 2.3 s)
    and keeps a small index in `%APPDATA%\Grace\chat_index.json` (786 KB). After that only the new
    part of each log is read. Grace used 52 MB in total with the index loaded.
- **Changes** (toolbar, in a git folder): shows what changed since the last commit, inside Grace.
  The changed files are on the left (+/− lines each); the chosen file's changes on the right,
  removed lines red and added lines green, with old and new line numbers. ←→ switch files,
  ↑↓ / wheel / PgUp / PgDn scroll, Esc closes. git runs only when you open it, never in the background.
- **Dev servers on the toolbar.** When a program in a tab listens on a port (`npm run dev`,
  `python -m http.server`), a "● localhost:3000 ↗" button shows up; click it to open the browser.
  The process watcher asks Windows which ports the tab's programs listen on (no process started).
- **Share a dev server with a link.** Click the share icon at the end of a "localhost:3000" button
  (or right-click the button). A card opens with an `https` link, a Copy button and a QR code for
  your phone.
  - Normally only you can open the link: whoever opens it must sign in with your account. The
    button then says "Only me" with a lock. "Anyone with the link" makes it public, after a warning,
    and the button says "Public" with a globe.
  - Microsoft's free dev tunnels tool makes the link. It is not part of Grace: the first time, Grace
    offers to install it (in a tab, where you read and accept it) and to sign in with GitHub or
    Microsoft in your browser. Grace never sees your password. The traffic goes through Microsoft's
    servers.
  - Sharing stops when you click "Stop sharing", when the tab closes or sleeps, when another tab
    takes the port, when Grace closes, or when the server was off for 30 seconds. So you can restart
    the server and keep the link. A new start of sharing gives a new link.
  - The first visit shows a warning page from Microsoft. Press Continue there.
- **Ask Claude about this.** Select text in any tab (an error in PowerShell), right-click > Ask
  Claude about this > pick a Claude tab. The text goes into that Claude's input in a code block,
  with the tab it came from, and that tab comes to the front. Nothing is sent: type your question
  and press Enter.
- **Open Claude in another folder.** Claude cannot move to another folder once it runs (its chat
  belongs to the folder it started in), so this opens a NEW tab with a fresh Claude there; the chat
  you were in keeps running. Three ways: the folder button on the toolbar (it shows the tab's folder;
  its menu also has your recent folders, "Show this folder in Explorer" and "Copy this folder's
  path"), the ⌄ menu next to +, or Ctrl+Shift+O (Windows' folder picker). The first time in a new
  folder Claude asks whether you trust it. Recent folders are kept in
  `%APPDATA%\Grace\recent_folders.json`.
- **Picture thumbnails.** Every line in a Claude tab that shows `[Image #3]` or an image file path
  gets a small picture at the right edge (about 3 text lines tall). Click it to see the picture big
  over the window; Esc or a click closes it. Pointing the mouse at the `[Image #3]` text itself also
  pops up a preview. Works for `.png .jpg .jpeg .gif .bmp .webp .ico .tif`. Claude keeps pasted
  pictures inside the chat log; Grace reads them from there. A picture you pasted but did not
  send yet is not in the log, so Grace keeps its own copy from the clipboard when you paste
  (Ctrl+V or ClaudeSnap).
  - The thumbnails take no columns: they float on empty space at the right edge, so the terminal
    keeps its full width. They never cover text (the end of a `────` line is fine). If there is no
    empty space within a few lines, that thumbnail is not drawn; hovering the text still works.
  - **Albums.** Pictures on lines close together (a list of paths, one empty line between is OK)
    become one card: 2 side by side, 3 as one wide + two small, 4 or more as a 2×2 grid where the
    last tile says "+N". Click a tile to open it big, then ← / → to see the others.
  - Paths with spaces, and paths split over two lines, are not detected yet.
- **Claude's chat looks like a chat app** (setting `chat_style`, on by default). The text itself
  is never changed, so selecting and copying work as before.
  - **Code blocks** get a box with the language name and a **Copy** button. Copy gives the exact
    code. Claude prints a ```bash block in the same white as a sentence, so the screen alone cannot
    tell code from text: Grace reads Claude's code blocks from the chat log and finds those lines
    on screen. A block shows its box once Claude has finished that message.
  - **Tool calls** (`● Update(...)`, `⎿ ...`, "Ran 3 shell commands") get dimmer text and a thin line
    on the left: green = done, red = failed, grey = running. Claude's answer stays bright.
  - **Markdown:** headings are drawn bigger, `---` is a real line, `- ` lists get `•` bullets,
    and `inline code` gets a soft background.
  - Links are real links (click for a menu, Ctrl+click opens) and `~~old~~` is struck through. Claude Code only does
    these for terminals it knows by name, so Grace tells it they work (`FORCE_HYPERLINK=1`,
    `CLAUDE_CODE_FORCE_STRIKETHROUGH=1`). New tabs get this; Refresh chat for open ones.
- **Select text with a normal drag**, even inside Claude's full-screen view. A click without
  dragging still goes to Claude. Double-click = word, triple-click = line. Ctrl+C copies.
  - The selection stays on its text when Claude scrolls (new output, or the mouse wheel).
  - Drag above the chat, or below it onto the input box, and Claude keeps scrolling while you
    select (farther = faster), so you can select more than one screen. Copy gets every
    selected line, also the ones that scrolled off.
- **Projects.** Tabs group by project on their own: the git repo their folder is in (a worktree
  counts as its main repo), or the folder itself. Tabs in your home folder go to "Other".
  - The **sidebar** has a card for every project, with its tabs. The card of the project you are
    in is bigger and says in words what each tab does ("Working for 2 min", "Waiting for your
    answer"). A project's colour is a soft light from its icon, never a filled block. A folded
    card still shows one small icon for each tab.
  - The strip on top shows only the project you are in. Ctrl+Shift+B (or the button at the top
    left) hides the sidebar; then the strip shows all tabs, each with its project's icon. Drag
    the space between the sidebar and the page to resize it.
  - **"1 needs you"** (or Ctrl+Shift+A) jumps to the next chat that waits for you. So does the
    **Answer** button on its row.
  - Ctrl+Shift+1..9 goes to that project, on the tab you left it at. Ctrl+1..9 picks a tab in
    the strip. New tabs open in the project you are in.
  - **Ctrl+Tab stays in the project** and goes round its tabs. **Ctrl+`** (the key above Tab) goes
    to the next project, at the tab you left it at; Ctrl+Shift+` goes back.
  - Click a project to fold it, drag it to move it, + starts a Claude chat there. Right-click:
    rename, colour, sleep all its tabs, close all its tabs.
  - Right-click a tab > Move to project puts it somewhere else. Double-click renames it.
  - Names, colours and order are in `%APPDATA%\Grace\projects.json` (`src/projects.rs`,
    `src/sidebar.rs`).
- **Tabs and split panes.** Drag tabs to reorder (inside their project). Drag the line between panes to resize.
  - **Split with an existing tab:** right-click a tab (or inside a pane) > Split with another tab ▸ >
    pick the tab under "On the right" or "Below". That tab's panes move in next to it. Nothing
    restarts: Claude keeps working and the chat is not touched.
  - **Move pane to its own tab** (right-click inside a pane) undoes it.
- **Grace's own menus** (`src/menu.rs`), the same everywhere: the top says what the menu is for,
  the four most used actions are buttons, the rest is a short list.
  - Sleep and Refresh say how much RAM they free. The colour under the mouse is shown on the
    project's icon before you pick it.
  - Keys: arrows, Enter, Esc, or the first letter of a line. The keys written beside a line work
    too, and mean the tab you right-clicked, not the open one.
- **RAM on every tab.** Amber above 1 GB, red above 2 GB. Hover the number to see which programs use it.
  The top-right meter shows the whole PC's RAM. Hover it for details.
- **Refresh chat** (right-click the tab, or click its RAM badge when it shows ↻). Claude restarts
  with the same chat. A long-running Claude keeps growing; a fresh one loads the same chat and uses
  far less. Measured on the same 320k-token chat: **1,655 MB (3 days old) → 580 MB fresh**.
  The badge shows ↻ when a Claude is over 1 GB and idle for 10+ minutes.
- **Bring in chats from Warp** (the ⌄ next to + > Bring in chats open in other windows). Every
  Claude chat open in another window becomes a sleeping tab here (0 MB) with its real title.
  Close it in Warp, then press Enter here. If it is still open there, Grace warns you first.
- **Zoom a pane** (Ctrl+Shift+Z): show one split pane full size; again to go back.
- **Sleep a tab** (right-click the tab > Sleep). This stops Claude and frees all its RAM.
  The chat is kept. Press Enter in that tab to resume it (`claude --resume` runs for you).
  This is the real fix for long chats: a 3-day-old chat can use 1.5 GB, and sleeping it gives that back.
- **A small icon** on each tab says what it does: part of an amber ring = Claude works, red with
  "!" = Claude asks you something, green check = done and you have not looked yet, grey ring =
  idle, moon = asleep, `>_` = a terminal, a page = a file. It reads the small status files Claude Code already writes,
  so it costs nothing.
- **Alerts.** When Claude finishes or needs you in a tab you are not looking at, the taskbar
  flashes and Windows shows a popup. Click the popup to jump to that tab.
- **Claude stays full-screen.** Claude Code turns its full-screen mode off for the whole PC
  after two starts that did not finish (closing a tab while Claude is still starting counts).
  Chats then run in the classic mode, where the input box and status lines scroll away with the
  chat. When `~/.claude/settings.json` says `"tui": "fullscreen"`, Grace starts Claude with
  `CLAUDE_CODE_NO_FLICKER=1` (Claude's own override), so it stays full-screen.
- **Tabs in the title bar.** Windows' own title bar is gone; the tab strip is the top of the
  window, with Grace's own minimize / maximize / close (`src/titlebar.rs`). The free space after
  the + button drags the window, double-click maximizes, right-click opens the window menu,
  the top edge resizes, and hovering maximize shows Windows 11's snap layouts.
- **Hover fades.** Tabs, the window buttons, + and the toolbar buttons fade their highlight in
  and out (0.16 s) instead of snapping (`src/fade.rs`). Measured: 0.39 ms per frame on average
  while hovering, and nothing extra drawn while idle.
- **Tabs.** The page is a card with round corners on a darker base. The open tab is a filled
  shape, the same as its row in the sidebar; the others are plain until you point at them. When
  room gets short a tab drops its RAM number first, then its ×, then its title.
  - A tab closes when you **let go** of the button (on its ×, or the middle button anywhere on
    it), and only if the mouse is still on that tab. Before, a middle click closed a tab on the
    press and the next tab (which had slid under the mouse) on the release.
  - For 0.4 s after a tab closes, another close click is ignored, so a quick double click
    cannot close the next tab too. The other tabs slide into place (0.18 s) instead of jumping.
- **Saved tabs.** Grace saves your tabs within a second or two of each change (`src/saver.rs`), so
  they come back however it ended: closed while a chat works, a crash, or Windows shutting down.
  After `/clear` or `/resume` inside Claude, the tab comes back with the chat you were in last.
  - Next start, they come back **asleep** (0 MB) and wait for Enter, so starting Grace never loads
    5 big chats at once.
  - They are in `%APPDATA%\Grace\session.json`, and once more in `session.copy.json` in case a power
    cut damages the first. To start with no tabs, delete both while Grace is closed.
- **Several Claude accounts at once.** The ⌄ next to + > Accounts > Add account… Give it a name,
  then sign in once, in Claude's own login screen. After that:
  - Right-click a project > Default account: new chats there use that account. Or pick one just
    for this chat: New chat with account.
  - **Move a chat:** right-click its tab > Continue with account. Grace asks first, waits until
    Claude is done, and starts the same chat again with the other account. The first message then
    reads the whole chat again, so it uses more of the limit.
  - Every account sees all chats, skills, agents and commands. Hooks, plugins, the status line
    and keys are not copied to an extra account.
  - Grace never opens or copies your logins, and never changes the account by itself.
    (`src/accounts.rs`)
- **Limits, model and context in Grace, not in the chat** (`src/limits.rs`). Claude's status line
  takes no room in the chat any more, except one empty line that Claude always keeps.
  - Under the projects: a ring for each account. Outside = the 5-hour limit, inside = the week.
    Green, amber from 60%, red from 85%. Point at a ring for the numbers.
  - Click the line to open it: the numbers of every account and when they start again, or
    "full in 40m" when you use it too fast.
  - In the bar under a tab, first and brightest: model, effort, and how full the context is.
    Then the buttons. Quiet at the right end: your pace (does the 5-hour limit last?), the network
    speed and the last commit. With less room they get shorter; point at them to see everything.
    The speed is measured every 3 seconds, not while Grace is minimized. git runs once for each
    new commit.
  - The numbers come from Claude itself, while a chat of that account runs. An account without a
    chat shows its last numbers, and later "seen 3h ago". Grace reads no login to ask for more.
  - Your own `statusLine` setting is not changed: outside Grace you still have it. In Grace too,
    with `status_in_grace = false`.
- **Claude in Chrome with several accounts.** The extension can be signed in to one account per
  Chrome profile. So give each account its own Chrome profile (Accounts > the account > Chrome
  profile) and keep them all open. "How to set up Chrome…" shows the steps. (`src/chrome.rs`)
- **Ctrl+P opens any file of the project.** Type a part of the name. With nothing typed you see
  the files that changed since the last commit. `app.rs:120` goes to that line, a pasted full
  path opens any file on the PC, Ctrl+Enter puts the file in the chat as an @mention.
  (`src/filefind.rs`)
- **Open files inside Grace.** Ctrl+click a path in the chat (or `grace.exe src\app.rs:42`, or
  Enter in the Changes viewer): the file opens next to the chat, at the line. Code has colours,
  Markdown is wrapped, pictures are shown. One pane holds several files, each a small tab.
  - **It keeps up with Claude.** When Claude changes the file, the new text comes in within about a
    second, the new lines glow for a moment, and the text you were reading stays where it was. Bars
    next to the line numbers show what changed since the last commit (green new, blue changed, red
    removed). Click `+12 −3` at the bottom, or press Alt+↓, to go from change to change.
  - **Ctrl+L asks Claude about it.** The selected lines (or the file's name) go into the chat next
    to it. You type the question; nothing is sent before you press Enter.
  - It only shows files. The button at the top right opens the file in your editor.
  - Files up to 20 MB. The files are saved with the tab. (`src/fileview.rs`, `src/filetext.rs`,
    `src/syntax.rs`)
- **Clickable paths and links.** Moving the mouse over a URL, a file path (`C:\x\report.pdf`,
  `src\app.rs:42`) or a link in Claude's chat gives it a soft blue highlight and underline.
  - **Click** opens Grace's own dropdown at the mouse: the link on top (icon, name, folder or
    full address), then Open, Copy link / Copy path, and for files Show in File Explorer (and
    "Open in VS Code" / "Open with <app>" when both make sense), each with an icon. Mouse or
    ↑↓ + Enter; Esc, a click outside or the wheel closes it. Dragging from a link still selects
    text. (`src/linkmenu.rs`)
  - **Ctrl+click** opens it straight away: code, text and pictures inside Grace (setting
    `open_files_in = "editor"` sends code to your editor instead).
  - The rest opens in its own app: PDF, video, Office files in the app Windows uses for them;
    folders in File Explorer. "Open in VS Code" (setting `editor`) goes to the line. Code files
    never go to Windows' app for them, because Windows thinks `.ts` is a video.
- **Kill on close.** Closing a tab or pane stops everything started in it (Claude, node, servers).
  Nothing is left running in the background.
- **Paste.** Ctrl+V pastes text. If the clipboard holds only a picture, Ctrl+V sends Alt+V, so
  Claude pastes the picture. A multi-line paste into a plain shell asks first (each line would run).
- **Drop files** on the window to paste their paths. Dropped on a file pane, they open there.
- **Find** in the output: Ctrl+Shift+F.
- **Screenshots from ClaudeSnap** go straight into a tab (see below).

## Shortcuts

| Keys | What |
|---|---|
| Ctrl+Shift+T | New tab (default profile = Claude) |
| Ctrl+Shift+O | Open Claude in another folder (new tab) |
| Ctrl+P | Open a file of this project |
| Ctrl+Shift+P | Find an old chat (any project) |
| Ctrl+Shift+I | Open / close Rich input for this tab |
| Ctrl+Shift+M | Mic: start / stop listening (Esc also stops) |
| Hold Right Alt | Push to talk: listens while held, types the words when you let go |
| Ctrl+Shift+Space, or the ⌄ next to + | New tab with another profile (PowerShell, Git Bash, cmd) |
| Ctrl+Shift+W | Close pane (or tab) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab of this project |
| Ctrl+` / Ctrl+Shift+` (the key above Tab) | Next / previous project, at the tab you left it at |
| Ctrl+1 … Ctrl+8, Ctrl+9 | Go to tab 1-8, last tab |
| Ctrl+Shift+PgUp / PgDn | Move tab left / right |
| Ctrl+Shift+D / Ctrl+Shift+E | Split right / split down |
| Ctrl+Alt+Arrow | Move to the pane in that direction |
| Ctrl+Shift+R, or double-click a tab | Rename tab |
| Ctrl+Shift+Z | Zoom the current pane (again = back) |
| Shift+Enter | New line inside Claude's prompt |
| Ctrl+C | Copy if text is selected, otherwise sends Ctrl+C |
| Ctrl+V, Ctrl+Shift+V, Shift+Insert | Paste |
| Ctrl+Shift+F | Find (Enter = older match, Shift+Enter = newer, Esc = close) |
| Shift+PgUp / PgDn, Ctrl+Shift+Home / End | Scroll |
| In a file: Ctrl+F, Ctrl+G | Find (Enter = next, Shift+Enter = before), go to a line |
| In a file: Ctrl+L | Put the selected lines into the chat |
| In a file: Alt+↓ / Alt+↑ | Next / previous change since the last commit |
| In a file: Ctrl+PgDn / PgUp, Ctrl+W | Next / previous file, close it |
| In a file: Alt+Z, Esc | Wrap long lines, back to the chat |
| Ctrl+= / Ctrl+- / Ctrl+0 | Font bigger / smaller / reset |
| Ctrl+, | Open the settings file |
| Middle-click a tab | Close it |

**Selecting text inside Claude:** Claude Code (with `"tui": "fullscreen"`) uses the mouse itself.
Grace still selects on a drag and sends Claude only plain clicks and the wheel.
Set `mouse_select = false` to give Claude every mouse event (then Shift+drag selects).

## Move your Warp chats over

Easiest: the ⌄ next to + > **Bring in chats open in other windows**. Each chat arrives asleep.
Close it in Warp, then press Enter in its Grace tab.

Or by hand: each running chat has an id. Run this for each one (Grace opens a tab and resumes it):

```
%LOCALAPPDATA%\Programs\Grace\grace.exe --resume <chat id>
```

The ids of running chats are in `%USERPROFILE%\.claude\sessions\<pid>.json` (`sessionId`).
Close the Warp tab first, so the same chat is not open twice.

## Long chats and "virtual scroll"

- Grace's own history is virtual: it keeps at most `scrollback_lines` (10,000) and draws only
  the rows on screen, so a long session costs the same as a short one. Measured: 20,000 lines
  printed → exactly 10,000 kept, whole app 91 MB.
- Rows are cached by their content, so text that scrolls up is not shaped again. Symbols and emoji
  are drawn once and reused as small pictures (Windows redraws colour glyphs slowly).
  Measured while text floods in, per frame: colour emoji 120 ms → 3.8 ms, Claude's symbols
  (⏺ ⎿ ✻ ❯) 42 ms → 1.3 ms, plain text 2.8 ms.
- Claude Code itself runs full-screen and scrolls its own chat (the mouse wheel goes to it).
  The memory that grows is inside Claude, so the fix is **Refresh chat** or **Sleep**.

## Settings

File: `%APPDATA%\Grace\config.toml` (Ctrl+, opens it). Restart Grace or use
the ⌄ next to + > Reload settings.

- `font_family`, `font_size` (points)
- `scrollback_lines`: old lines kept per pane (default 10,000). Older lines are dropped, so a pane's
  memory stays flat however long it runs.
- `default_profile`, `profiles`: what new tabs run, and in which folder.
- `claude_command`: used to resume chats (`--resume <id>` is added).
- `fallback_shell`: when a Claude-only tab's chat ends, this shell starts in the same folder.
- `ram_warn_mb` (default 1024), `editor` (default `code`), `open_files_in` (`grace` or `editor`), `copy_on_select`, `cursor_blink`,
  `confirm_multiline_paste`, `restore_tabs`, `notify_popup`.
- `cursor_blink` (default true): the cursor blinks at Windows' speed (Settings > Accessibility >
  Text cursor) with soft fades. It stays solid while you type or while it moves, and stops blinking
  after Windows' caret timeout (5 seconds) without typing, like Notepad. Measured: blinking costs
  0.8-2% of one core while it fades, 0.16% once it stops. `false` = never blink.
- `fast_symbols` (default true): the symbol/emoji picture cache. Set false if symbols look wrong.
- `input_box` (default false): open the Rich input box under Claude tabs from the start.
- `toolbar` (default true): the bar with the mic and Rich input buttons under Claude tabs.
- `status_in_grace` (default true): limits, model and context show in Grace. `false` = your own
  status line in the chat, and no limits in the sidebar. Counts for chats you start after that.
- `instant_typing` (default true): show typed letters before Claude draws them.
- `thumbnails` (default true): small pictures at the right edge, click to open big.
- `mouse_select` (default true): a drag selects text even when the program uses the mouse.
- `chat_style` (default true): code boxes with Copy, dimmer tool calls, bigger headings in
  Claude tabs. `false` = Claude's text exactly as Claude draws it.
- `voice_engine` (default "auto"): the mic. "auto" = Whisper on this PC. Or Windows' own engines:
  "windows" (modern, else offline), "modern", "offline", or "win+h" (open Windows' voice typing
  panel, the old way).
- `voice_model` (default "base.en"): the Whisper model. "small.en" (488 MB) is better with accents
  and noise but about 3x slower; it is downloaded the first time it is chosen.
- `voice_language` (default ""): language for Windows' modern engine, like "en-IN" or "en-US".
  "" = Windows' speech language. (The offline engine uses the one installed: here en-GB.)
- `voice_hold` (default true): hold Right Alt to talk.
- `devtunnel` (default ""): the full path of `devtunnel.exe`, for sharing a dev server. "" = Grace
  looks for it by itself.

## Testing a new build without touching the one you work in

`grace.exe --dev` starts a separate test copy: its own window ("Grace (test copy)"),
its own pipe (`\\.\pipe\grace-dev-<username>`) and its own settings folder
(`%APPDATA%\Grace-dev`). It opens behind other windows and never takes the keyboard.
Extra pipe commands for tests: `{"cmd":"type","text":"..."}`, `{"cmd":"key","vk":13,"shift":true}`,
`{"cmd":"box"}` (box text, caret, selection), `{"cmd":"boxhit","x":..,"y":..}`.
`{"cmd":"finder","query":"webhook"}` searches old chats, `{"cmd":"finder","pick":0}` opens one;
`{"cmd":"link","x":..,"y":..,"label":"Copy"}` clicks a link and picks from its menu (test copy);
`{"cmd":"diff","tab":2}` opens the diff viewer; `{"cmd":"menu_pick","menu":"pane","label":"..."}`
picks a right-click menu line; `{"cmd":"menu"}` says what menu is open; `{"cmd":"mouse","do":"down","x":..,"y":..}` (down/move/up/wheel).
`{"cmd":"dump","styles":true}` also gives each row's colours and what the chat look found
(`chat`: code boxes, tool rails, headings; `code_buttons`: where the Copy buttons are).
Mic tests: `{"cmd":"voice","wav":"C:/say.wav"}` makes the mic listen to a .wav file (test copy
only), `{"cmd":"voice_hold","down":true}` / `false` acts like Right Alt, `{"cmd":"voice_state"}`
shows what it heard so far, `{"cmd":"voice_heard","text":"..."}` pretends it heard words.
Sharing a port: `{"cmd":"share"}` tells what is shared and what the card shows, `"do":"open","port":3000`
opens the card, `"do":"click","button":"Copy"` presses a button, `"do":"age","port":3000,"secs":31` lets
time pass. The variable `GRACE_DEVTUNNEL` sets a stand-in for the tool; then nothing opens or is copied for real.

Limits: `{"cmd":"limits"}` tells what the sidebar and the bar show, `"open":true` / `false` opens and
closes them. `grace --dev --status` with Claude's JSON on its input is what Claude itself runs
(`GRACE_PANE` says for which pane).

To update the installed copy while it is running: rename `grace.exe` to `grace.old.exe`
(Windows allows renaming a running program), copy the new one in, and restart Grace when convenient.

## ClaudeSnap

`J:\Projects\claude-snap` now sends to Grace first and falls back to Warp. With Grace
there are no fake key presses: it asks Grace to paste into the tab directly, so reordering tabs
or holding a key cannot break it. ClaudeSnap must be rebuilt and restarted to get this.

## The local pipe (for scripts)

`grace.exe --send '<json>'` or write one JSON line to `\\.\pipe\grace-<username>`
(the old name `\\.\pipe\pulseterm-<username>` works too):

- `{"cmd":"list"}` - tabs with title, status, RAM, chat id
- `{"cmd":"paste","tab":2,"text":"why?","image":true,"submit":false}`
- `{"cmd":"send","tab":2,"text":"ls\r"}` - raw keys
- `{"cmd":"dump","tab":2}` - the visible screen as text
- `{"cmd":"new_tab","profile":"PowerShell","cwd":"C:\\"}`, `{"cmd":"new_tab","resume":"<chat id>"}`
- `{"cmd":"focus","tab":2}`, `{"cmd":"split","tab":2,"vertical":true}`,
  `{"cmd":"sleep","tab":2}`, `{"cmd":"resume","tab":2}`, `{"cmd":"refresh","tab":2}`, `{"cmd":"close_tab","tab":2}`
- `{"cmd":"open_file","path":"C:\\x\\app.rs","line":42}` shows a file; `{"cmd":"file"}` tells what it shows
- `{"cmd":"import"}`, `{"cmd":"zoom"}`, `{"cmd":"selection"}`, `{"cmd":"scroll","to":"top"}`
- `{"cmd":"join","tab":3,"into":1,"vertical":true}` - tab 3 moves next to tab 1's focused pane
  (`vertical: false` = below). `{"cmd":"detach","tab":1}` - tab 1's focused pane gets its own tab.
- `list` also returns speed numbers: `frame_avg_ms`, `frame_max_ms`, `perf_ms` (lock wait, copy, draw)

`tab` is 1-based. Leave it out for the active tab.

## How it is built (for whoever changes it)

Going on with the work on another PC? Read `docs/HANDOFF.md` first. Window tests: `tests/window/`.

- Rust. The terminal core is `alacritty_terminal` (the same one the Zed editor uses): it reads the
  codes programs send. Windows ConPTY runs the shell.
- Drawing: Direct2D + DirectWrite (the text engine Windows Terminal uses), so emoji, symbols and
  Hindi come out right. Each screen row keeps its shaped text and is only re-shaped when it changes.
  Box-drawing lines are drawn by hand so they join between rows.
- `src/procmon.rs`: one background thread. Every second it reads Claude's status files; every 4th
  second it lists processes for the RAM numbers. It starts no processes.
- Each tab's programs run inside a Windows "job". Closing the job stops all of them at once.
- Build: `cargo build --release -j 4` (first build ~4 minutes). Then copy
  `target\release\grace.exe` to `%LOCALAPPDATA%\Programs\Grace\`.
- The app icon lives inside the exe (`build.rs` adds `assets/grace.rc`). The build needs the
  Windows SDK's `rc.exe` (comes with the Visual Studio C++ build tools). To change the icon, edit
  and run `python assets/make_icon.py` (needs Pillow), then build again.
- Log file: `%APPDATA%\Grace\grace.log`. A crash writes its reason and code lines there
  (keep `grace.pdb` next to the exe for line numbers).

## Known gaps (version 1)

- Tested by script, not yet by hand: the Windows popup, drag and drop, typing in other languages
  (IME), moving the window between screens with different scaling.
- The symbol/emoji picture cache was measured but not yet seen on screen (the PC was locked).
  If symbols look wrong, set `fast_symbols = false`.
- One unexplained exit happened during a 20,000-line flood test at 98% system RAM. It did not happen
  again in 3 repeats. The crash logger is now on, so a repeat will leave its reason in the log.
- ClaudeSnap → Grace compiles, but has not been tried end to end yet.
