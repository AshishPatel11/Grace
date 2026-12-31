# The guide to Grace

Everything Grace does, all shortcuts and all settings. New here? Start with the
[README](../README.md).

- [Install, update, uninstall](#install-update-uninstall)
- [The first start](#the-first-start)
- [Projects and tabs](#projects-and-tabs)
- [Sleep, refresh, saved tabs](#sleep-refresh-saved-tabs)
- [Chats](#chats)
- [Reading the chat](#reading-the-chat)
- [Typing and talking](#typing-and-talking)
- [Files and changes](#files-and-changes)
- [Dev servers](#dev-servers)
- [Work and private account side by side](#work-and-private-account-side-by-side)
- [Limits, model and context](#limits-model-and-context)
- [Shortcuts](#shortcuts)
- [Settings](#settings)
- [Command line](#command-line)
- [Scripts: the local pipe](#scripts-the-local-pipe)
- [Speed and memory](#speed-and-memory)
- [When something goes wrong](#when-something-goes-wrong)

"The ☰ menu" is the button next to + at the top. **F1** shows all shortcuts, **Ctrl+,** the settings.

## Install, update, uninstall

You need 64-bit Windows and [Claude Code](https://code.claude.com/docs/en/setup). Grace is made
and tested on Windows 11. On Windows 10 use a version after 0.1.3, see [below](#when-something-goes-wrong).
[Git for Windows](https://git-scm.com/downloads/win) is optional. Without it, Grace cannot show what
changed in a project.

**Install.** Download `grace.exe` from the [latest release](../../../releases/latest) and start it. It
asks what you want:

- **Install** copies it to `%LOCALAPPDATA%\Programs\Grace`, makes a shortcut in the Start menu, and adds
  Grace to Windows' list of apps. Only for you, without admin rights. Then you can delete the download.
- **Only run it** installs nothing. Grace does not ask again for that folder.

**"Windows protected your PC".** Windows shows this for programs that are not signed and that it does
not know. Grace is not signed yet. The message does not mean that Windows found something bad, and
it does not mean that the file is safe. So check it first:

1. In PowerShell, in the folder of the file: `Get-FileHash .\grace.exe`
2. Open `grace.exe.sha256` from the release page in Notepad and compare the long numbers. They must be the
   same. Small and capital letters do not matter.
3. Start the file. Press **More info**, then **Run anyway**.

This shows that you have the file from the release page. The file there is built by GitHub from the code in
this repo ([release.yml](../.github/workflows/release.yml)).

**Smart App Control.** Some Windows 11 PCs have this extra guard on. It can block programs that are
not signed, and it has no "Run anyway" for a single program. See
[Microsoft's page](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003).
Do not turn it off only for Grace.

**Update.** Once a day Grace looks if there is a newer one. Then **Update ready** stands at the bottom of the
sidebar, or a small dot on the sidebar's button when it is closed. The ☰ menu has it too. Nothing is
installed before you say so.

- From the Microsoft Store: **Update now** lets the Store do it. Grace closes for that, and your tabs come back.
- A downloaded `grace.exe`: **Download** opens the page. Start the new `grace.exe`. It offers to update.

`check_updates = false` in the settings switches it off. An open Grace stays open, so your chats go on. Close it when they are done and start it again:
then the new version runs.

**Uninstall.** Close Grace first. Then: Windows Settings > Apps > Installed apps > Grace > Uninstall. This
removes the program, the shortcut and the speech model. Your settings and saved tabs stay, unless you
tick "Also delete Grace's settings and saved tabs". Claude Code, your chats and your accounts are not
touched. To remove really everything, see [PRIVACY.md](../PRIVACY.md#remove-everything).

**Without questions, for scripts:**

| Command | What |
|---|---|
| `grace.exe --install` | Installs or updates, without the question, then opens Grace |
| `grace.exe --install --quiet` | The same, but shows no window and does not open Grace |
| `grace.exe --uninstall` | Asks, then removes Grace |
| `grace.exe --uninstall --quiet` | Removes Grace without asking. Settings and saved tabs stay |

The exit code is 0 when it worked, 1 when it failed, 2 when you closed the question, and 3 when Grace is
still open and cannot be removed.

## The first start

A new Grace opens a page with the first steps. It is a tab, and it goes away with the first chat you open from it.

1. **Claude Code:** Grace says if it found it. If not, a button opens the setup page. Come back to Grace after that.
2. **Choose a folder:** Claude starts in it. That is your first project.
3. **Bring in your open chats:** only if Claude Code runs in other windows now.

Enter does the next step. "Start without a project" opens a chat in your user folder. Settings > Advanced > The
welcome page shows it again.

## Projects and tabs

**Projects.** Tabs group by project on their own. The project is the git repo of the tab's folder (a
worktree counts as its main repo), or the folder itself. Tabs in your home folder go to "Other".

- The **sidebar** has a card for each project, with its tabs. The card of the project you are in is
  bigger and says what each tab does: "Working for 2 min", "Waiting for your answer". A folded card
  still shows a small icon for each tab.
- The strip at the top shows only the tabs of the project you are in. Ctrl+Shift+B, or the button at
  the top left, hides the sidebar. Then the strip shows all tabs. Drag the edge of the sidebar to
  make it wider or narrower.
- **"1 needs you"** (or Ctrl+Shift+A) jumps to the next chat that waits for you. So does the
  **Answer** button on its row.
- Ctrl+Shift+1 to 9 goes to that project, at the tab you left it at. Ctrl+Tab stays in the project
  and goes round its tabs. Ctrl+` (the key above Tab) goes to the next project.
- Click a project to fold it, drag it to move it. Its + starts a Claude chat there. Right-click it to
  rename it, give it a colour, or put all its tabs to sleep or close them.
- Right-click a tab > Move to project puts it somewhere else.

**Icons.** Part of an amber ring: Claude works. Red with "!": Claude asks you something. Green check:
done, and you have not looked yet. Grey ring: idle. Moon: asleep. `>_`: a terminal. A page: a file.

**Alerts.** When Claude finishes or needs you in a tab you are not looking at, the taskbar flashes and
Windows shows a popup. Click it to go to that tab.

**Tabs.** Drag a tab to move it inside its project. Double-click renames it. Middle-click closes it.
For 0.4 seconds after a tab closes, another close click is ignored, so a quick double click cannot
close the next tab too.

**Closing stops everything.** When you close a tab, a pane or Grace, the programs started in it stop
too: Claude, node, servers.

**Split panes.**

- Ctrl+Shift+D splits to the right, Ctrl+Shift+E down. Drag the line between panes to resize them.
- To put two open tabs next to each other, right-click a tab > Split with another tab. Nothing
  restarts.
- "Move pane to its own tab" (right-click inside a pane) undoes it.
- Ctrl+Shift+Z shows one pane in full size. Again to go back.

**The window.** The tabs are in the title bar. The free space after the + moves the window, and a
double-click there makes it full size. Point at the maximize button for Windows 11's snap layouts.

**Menus.** Arrow keys, Enter, Esc and the first letter of a line work in every menu. The keys written
beside a line work too, and mean the tab you right-clicked.

**Another folder.** Claude cannot move to another folder once it runs. So Grace opens a new tab with
a new chat there, and the old one goes on. Three ways: Ctrl+Shift+O, the folder button under the chat,
or the ☰ menu. The first time in a folder, Claude asks whether you trust it.

## Sleep, refresh, saved tabs

**Memory of a tab.** Each tab shows how much memory its programs use: amber above 1 GB, red above
2 GB. Point at the number to see which programs. The meter at the top right is for the whole PC.

**Sleep** (right-click the tab > Sleep) stops Claude in that tab and gives all its memory back. The
chat is kept. Press Enter in the tab to go on. This also stops other programs in the tab, like a
server.

**Refresh chat** (right-click the tab, or click the number when it shows ↻) starts Claude again with
the same chat. A Claude that has run for days uses much more memory than a new one with the same chat.
Measured on 2026-11-03 with one long chat (about 320,000 tokens): 1,655 MB after 3 days, 580 MB after
the refresh. The ↻ shows when a Claude uses over 1 GB and was idle for 10 minutes or more.

**Saved tabs.** Grace saves your tabs a second or two after each change. They come back after you
close it, after a crash, and after Windows shuts down. They come back asleep and use no memory until
you press Enter in them. After `/clear` or `/resume` inside Claude, the tab comes back with the chat
you were in last. To start with no tabs, close Grace and delete `session.json` and
`session.copy.json` in `%APPDATA%\Grace`.

## Chats

**Find an old chat** (Ctrl+Shift+P, or the ☰ menu). This searches every Claude Code chat on your PC,
in all projects. Type a few words. Chats with the words in the title come first, then chats where you
or Claude wrote them. Enter opens the chat as a sleeping tab in its own folder. Enter again goes on
with it.

- The first search reads all your chat logs and keeps a small index, so the next ones are fast.
  Measured on 2026-11-19: 51 chats, 887 MB, 2.3 seconds.
- The index holds parts of your chats as plain text. See [PRIVACY.md](../PRIVACY.md#what-grace-writes).

**Bring in chats from other windows** (the ☰ menu > Bring in chats open in other windows). Each Claude
chat that runs in another terminal becomes a sleeping tab here. Close it there first, then press Enter
here, so that the same chat is not open twice. If it is still open, Grace warns you.

**Ask Claude about this.** Select text in any tab, for example an error in PowerShell. Right-click >
Ask Claude about this > pick a chat. The text goes into that chat's input in a code block. Nothing is
sent until you press Enter.

## Reading the chat

Grace changes how Claude's text looks, never the text itself. So selecting and copying work as usual.
`chat_style = false` turns this look off.

- **Code blocks** get a box with the language and a **Copy** button. Copy gives the exact code. The
  box shows once Claude has finished that message.
- **Tool calls** get dimmer text and a thin line on the left. Green: done. Red: failed. Grey: running.
- **Headings** are bigger, `---` is a real line, lists get bullets, and `inline code` gets a soft
  background.

**Links and paths.** Web addresses, file paths (`src\app.rs:42`) and links in the chat light up under
the mouse.

- **Click** opens a small menu: Open, Copy link or Copy path, and for files also Show in File Explorer
  and Open in your editor.
- **Ctrl+click** opens it at once. Code, text and pictures open inside Grace. PDF, video and Office
  files open in the app that Windows uses for them. Folders open in File Explorer. A program is not
  started: File Explorer shows where it is.
- A path may have spaces (`C:\My Docs\plan one.md`), and go on in the next row. Grace then looks which
  file is really there. It does not do that for a path to another PC (`\\server\...`): there a link
  ends at the first space.
- Grace opens web links (`http`, `https`) and mail links. Other kinds, like `vscode://`, can only be
  copied: with some of them a chat could start programs on your PC.
- Look at the address before you open a link. The text of a link can differ from where it goes. The
  menu shows the full address.

**Pictures.** A line with `[Image #3]` or the path of a picture gets a small picture at the right edge.
Click it to see it big. Several close together become one card: use ← and → to go through them. If
there is no free space, the small picture is left out, and pointing at the text still shows it. Works
for png, jpg, gif, bmp, webp, ico and tif. Paths with spaces, and paths split over two lines, are not
found. `thumbnails = false` turns it off.

**Selecting text** works with a normal drag, also when Claude runs full-screen. A click without a drag
still goes to Claude. Double-click takes a word, triple-click a line. Ctrl+C copies.

- The selection stays on its text when the chat scrolls.
- Drag above or below the chat and it keeps scrolling while you select. Copy gets all lines, also
  the ones that scrolled away.
- `mouse_select = false` gives Claude every mouse event. Then Shift+drag selects.

**Find** in the output of a tab: Ctrl+Shift+F.

**Full-screen Claude.** Claude Code can turn its full-screen view off by itself after starts that did
not finish. If your Claude settings say `"tui": "fullscreen"`, Grace starts Claude so that it stays
full-screen (with Claude's own variable `CLAUDE_CODE_NO_FLICKER=1`).

## Typing and talking

**Instant typing.** In a long chat Claude can need a moment before it draws a letter. Grace shows the
letter at once, and Claude's own drawing replaces it. Only plain letters, spaces and Backspace at the
end of your text are shown early. `instant_typing = false` turns it off.

**Push to talk.** Hold **Right Alt**, speak, let go. The words appear in Claude's input about a second
later. Nothing is sent until you press Enter.

- A tap under 0.3 seconds types nothing. Right Alt with another key still types that letter (AltGr+E
  is é).
- The **mic button** under the chat (or Ctrl+Shift+M) does the same: click to start, click again or
  press Esc to stop. It is red while it listens.
- One recording is at most 2 minutes long.
- The engine is Whisper, a speech model that runs on your PC. **Your voice does not leave the PC.** It
  understands English.
- The first time, **click the mic button** (or press Ctrl+Shift+M): Grace downloads the model, about
  160 MB, once. Then hold Right Alt and talk. Nothing is downloaded before that click. Each file is
  checked against a fixed fingerprint. [PRIVACY.md](../PRIVACY.md#what-leaves-your-pc) says where it
  comes from.
- Measured on 2026-11-04 on an Intel i5-12400F: 7 seconds of speech took 1.2 seconds.
- You can use Windows' own speech engines instead (`voice_engine`), also for other languages. Some of
  them send your voice to Microsoft: see [Settings](#settings).

**Rich input** (Ctrl+Shift+I) is a bigger box for writing long messages, with everything you know from
an editor: select with the mouse or Shift+arrows, Ctrl+arrows, Ctrl+Z and Ctrl+Y. Shift+Enter makes a
new line, Enter sends. Ctrl+Up and Ctrl+Down bring back messages you sent from the box.

- While the box is empty, Enter, arrows, Tab and Backspace go to Claude, so its menus work.
- Esc, Shift+Tab, PgUp, PgDn and Alt+keys always go to Claude.
- A `/` in the empty box goes straight to Claude, so its list of commands shows.
- While Claude asks you something, every key goes to Claude.

**Paste.** Ctrl+V takes what you copied:

- **Text.** When you paste several lines into a plain shell, Grace asks first, because each line would run.
- **A picture**, like a screenshot: Claude gets the picture. A plain shell cannot take one.
- **Files or folders** copied in Explorer: their paths. Claude makes `[Image #1]` of the path of a PNG,
  JPG, GIF or WebP picture, and can open other files by their path. In a file pane, the files open there.

If text and a picture were copied together, like cells in Excel, Ctrl+V pastes the text.

**Drop files** on the window to paste their paths. Dropped on a file pane, they open there.

## Files and changes

**Open any file** (Ctrl+P). Type a part of the name. With nothing typed you see the files that changed
since the last commit. `app.rs:120` goes to that line. A full path opens any file on the PC.
Ctrl+Enter puts the file into the chat as an @mention.

**The file pane.** Ctrl+click a path in the chat, and the file opens next to it, at the line. Code has
colours, Markdown is wrapped, pictures are shown. One pane holds up to 10 files, each a small tab. It
shows files up to 20 MB. It cannot edit them: the button at the top right opens your editor.

- **It follows Claude.** When Claude changes the file, the new text shows within about a second. The
  new lines glow for a moment, and the part you read stays where it was.
- Bars next to the line numbers show what changed since the last commit: green is new, blue is
  changed, red is removed. Alt+↓ goes to the next change.
- **Ctrl+L** puts the selected lines (or the file's name) into the chat next to it. You type the
  question.

**Changes** (the button under a chat, in a git folder) shows all changed files since the last commit.
The files are on the left, the changes on the right. ← and → switch files, Esc closes.

## Dev servers

When a program in a tab listens on a port (`npm run dev`), a "localhost:3000" button shows under the
tab. Click it to open the browser.

**Share it with a link.** Click the share icon at the end of that button. A card gives you an `https`
link, a Copy button and a QR code for your phone.

- **Only me** is the normal way: whoever opens the link must sign in with your account.
- **Anyone with the link** makes it public. Grace warns you first. Everybody who has the link can then
  use your dev server.
- The link is made by Microsoft's dev tunnels. It is a separate tool. The first time, Grace offers to
  install it, in a tab where you see and accept it, and to sign in with GitHub or Microsoft in your
  browser. Grace never sees your password.
- **The traffic goes through Microsoft's servers**, and [Microsoft's terms](https://aka.ms/devtunnels/tos)
  count for it. They allow it to develop and test your own applications. Read them before you use it
  at work.
- Sharing stops when you click Stop sharing, when the tab closes or sleeps, when another tab takes the
  port, when Grace closes, or when the server is off for 30 seconds. A new start gives a new link.
- An account can have 10 tunnels. Grace deletes its own when you stop sharing. One can stay when Grace closes
  or crashes while it shares: Grace deletes it the next time you share.
- "Your account has 10 tunnels" means that they are from somewhere else, for example from your editor,
  another PC or an older Grace. `devtunnel list` shows them, `devtunnel delete` with a name deletes one.
- The first visit shows a warning page from Microsoft. Press Continue there.

## Work and private account side by side

You can use more than one Claude account at the same time, for example the one from work and your own.
Use only accounts that are yours to use.

- **Add one:** the ☰ menu > Accounts > Add account… Give it a name, then sign in once, in Claude's own
  sign-in screen. The sign-in page takes the account your browser is signed in to, so check it before
  you approve.
- **Choose one:** right-click a project > Default account. New chats there use that account. Or take
  New chat with account for one chat.
- **Move a chat:** right-click its tab > Continue with account. Grace asks first, waits until Claude is
  done, then starts the same chat with the other account. The first message then reads the whole chat
  again, so it uses more of that account's plan. If the account belongs to a company or school, its admins may be able to
  read the chat.
- All accounts on your PC share the same chats, skills, agents and commands. Hooks, plugins, the status
  line and keys are not copied to an added account.
- Grace never opens or copies your sign-ins, and it never changes the account by itself.
- "Remove from Grace…" takes the account out of the list. Its folder (`.claude-<name>` in your user
  folder) and its sign-in stay on the PC.

**Claude in Chrome.** The browser extension can be signed in to one account for each Chrome profile. So
give each account its own profile: Accounts > the account > Chrome profile. "How to set up Chrome…"
shows the steps. Do not sign out of the extension in a profile you use: that deletes its saved
shortcuts and scheduled tasks.

## Limits, model and context

Claude Code tells its status line how much of your plan you have used. Grace shows that itself, so it
takes no room in the chat, except one empty line that Claude always keeps.

- **Under the projects** there is a ring for each account. Outside is the 5-hour limit, inside is the
  week. Green, amber from 60%, red from 85%. Click the line for the numbers and for when they start
  again.
- **Under the chat:** the model, the effort, and how full the context is. At the right end your pace,
  the network speed of the PC and the last commit. Point at one to read all of it.
- **New without a chat:** every 5 minutes Grace asks Claude Code for the numbers of each account, and also
  when you open the list and they are older than a minute. No message is sent, so it takes nothing from your
  plan. A chat brings its numbers with every answer. Point at an account to see how new they are.
- Grace asks only while you see the sidebar and somebody uses the PC. Without an answer it waits longer, up to
  an hour, and shows the last numbers with their age.
- "Not signed in?" means that Claude has no limits for this account: type `/login` in a chat of it. An account
  that uses an API key has none either.
- `limits_every` in the [settings](#settings) changes the 5 minutes. `0` switches it off. It needs Claude Code
  2.1.169 or newer.
- Your own `statusLine` setting is not changed. `status_in_grace = false` shows it in Grace too.

## Shortcuts

| Keys | What |
|---|---|
| Ctrl+Shift+T | New tab (the default profile) |
| F1 | All shortcuts, on a drawn keyboard and as a list |
| Ctrl+Shift+Space, or the ☰ menu | New tab with another profile: PowerShell, Git Bash, Command Prompt |
| Ctrl+Shift+O | Claude in another folder (new tab) |
| Ctrl+Shift+P | Find an old chat |
| Ctrl+P | Open a file of this project |
| Ctrl+Shift+A | Go to the next chat that needs you |
| Ctrl+Shift+B | Show or hide the sidebar |
| Ctrl+Shift+G | Git: commits, branches, commit and push |
| Hold Right Alt | Talk: listens while you hold it, types the words when you let go |
| Ctrl+Shift+M | Mic on or off (Esc also stops it) |
| Ctrl+Shift+I | Open or close Rich input |
| Ctrl+Shift+W | Close the pane (or the tab) |
| Ctrl+Tab, Ctrl+Shift+Tab | Next or previous tab of this project |
| Ctrl+\`, Ctrl+Shift+\` (the key above Tab) | Next or previous project |
| Ctrl+Shift+1 to 9 | Go to that project |
| Ctrl+1 to 8, Ctrl+9 | Go to tab 1 to 8, last tab |
| Ctrl+Shift+PgUp, PgDn | Move the tab left or right |
| Ctrl+Shift+D, Ctrl+Shift+E | Split right, split down |
| Ctrl+Alt+arrow | Go to the pane in that direction |
| Ctrl+Shift+Z | Show one pane in full size, and back |
| Ctrl+Shift+R, or double-click the tab | Rename the tab |
| Middle-click a tab | Close it |
| Shift+Enter | New line in Claude's input |
| Ctrl+↑, Ctrl+↓ in Rich input | What you sent before, and back |
| Ctrl+C | Copy if text is selected. Otherwise it sends Ctrl+C |
| Ctrl+V, Ctrl+Shift+V, Shift+Insert | Paste |
| Ctrl+Shift+F | Find. Enter: older match. Shift+Enter: newer match |
| Shift+PgUp, Shift+PgDn, Ctrl+Shift+Home, Ctrl+Shift+End | Scroll |
| Ctrl+=, Ctrl+-, Ctrl+0 | Bigger text, smaller text, back to normal |
| Ctrl+, | The settings |
| In a file: Ctrl+F, Ctrl+G | Find, go to a line |
| In a file: Ctrl+L | Put the selected lines into the chat |
| In a file: Alt+↓, Alt+↑ | Next or previous change since the last commit |
| In a file: Ctrl+PgDn, Ctrl+PgUp, Ctrl+W | Next or previous file, close it |
| In a file: Alt+Z, Esc | Wrap long lines, go back to the chat |

## Git

**Ctrl+Shift+G**, the ☰ menu > Git, or a click on the last commit in the bar under a chat. It shows the
commits as a graph, what is not committed yet, and your branches. The line you are on shines.

- **Several repos in one folder:** each has a card on top, also submodules and worktrees. Each one keeps its
  own git settings. Under "Ready to commit" stands the name that a commit gets there.
- **Commit:** tick the files, say what changed, press Commit or Ctrl+Enter. "Let Claude write it" sends the
  ticked changes to Claude and puts its words in the box. You can change them.
- **A commit in the graph:** click it to see its files. Click a file to see what changed. "Ask Claude" puts
  the commit into your message and sends nothing. The arrow takes the commit back with a new commit.
- **All branches** over the graph: show all of them, or only one.
- **Branches:** click one to switch to it. Right-click: merge, new branch, delete.
- **The box icon** puts all your changes aside. They wait in the list of branches.
- **Conflicts:** the files marked with "!" need you. Ask Claude to solve them, or stop the merge.

Grace asks first before anything that can lose work. Reset, rebase and forced pushes are not there: use the
command line or ask Claude.

**Its place:** the three small buttons in the title bar put Git in its own tab, beside the chat or under it.
Every tab can also be dragged down into the page: let go where the copper area is.

| Keys | What |
|---|---|
| ↑ ↓, Enter, Esc | Go through the commits, see the changes, close it |
| Ctrl+F or / | Find a commit by its words, a person or its id |
| Ctrl+C | Copy the open commit's id |
| F5 | Look again |

## Vim keys

They are off at first. Take the ☰ menu > **Turn on Vim keys**. The list of all keys opens then. `g?`
or ☰ > Change the Vim keys shows it again.

| Where | How |
|---|---|
| A chat or a shell | **Ctrl+Shift+X** starts reading. Now `j`, `k`, `/`, `v`, `y` and the others move, find, select and copy, and nothing you type reaches Claude. `i` types again |
| An open file | Always on. A file is only shown, so you cannot change it |
| Rich input | You type as always. **Esc** goes to normal mode, `i` types again. Enter sends in both |
| Claude's own line | Chats that you open after you turned Vim keys on have Claude's own Vim mode |

- While you read a chat, Esc only ends a selection or a half typed command. It does not stop Claude.
- What you copy with `y` is on the Windows clipboard. What you delete is only for `p` in Grace.
- `n` after `/` goes up in a chat, to older lines. In a file it goes down. `/` in a Claude chat finds
  what is on the screen, like Ctrl+Shift+F.
- Panes and tabs: `Ctrl+W h j k l` goes to a pane, `Ctrl+W v` and `s` split, `gt` and `gT` change the tab,
  `]p` and `[p` the project, `gn` goes to a chat that needs you, `Space f` opens a file.

**Change a key.** Open the list, type what you look for ("half a page"), press Enter, press the new
keys, press Enter. Grace says before you save if another action loses its key. Del gives an action
Vim's own key back, and Backspace while it waits for keys takes the key away.

The list writes your changes into the settings file. You can write them there yourself, too:

```toml
vim = true

[vim_keys]
half_down = "<C-j>"        # Ctrl+J
next_tab = ["gt", "<C-n>"] # two ways
leave_insert = ["<Esc>", "jk"]
repeat = ""                # no key
```

## Settings

**Ctrl+,** or the ☰ menu > **Settings**. A change counts at once, and Grace saves it. If one counts only for new
chats or after a restart, the line at the bottom says so. Type a word to search in all of them.

Everything is in one file, `%APPDATA%\Grace\config.toml`. Settings > Advanced opens it. You need it for a new
kind of tab (`profiles`) and to write [Vim keys](#vim-keys) by hand. Grace reads it again when you come back to its
window. When Grace changes a setting, only that line of the file changes, and your comments stay. If the file has a
mistake, the settings say so, and Grace goes on with the values it had. At a start it uses the normal values then.

| Setting | Normal value | What |
|---|---|---|
| `font_family`, `font_size` | `Cascadia Mono`, `11` | The text of the terminal. Size in points |
| `scrollback_lines` | `10000` | Old lines kept in each pane. More lines use more memory |
| `default_profile` | `Claude` | What Ctrl+Shift+T opens |
| `profiles` | Claude, PowerShell, Command Prompt, and Git Bash if you have it | What a new tab runs (`command`), and in which folder (`cwd`) |
| `claude_command` | `claude` | Used to go on with a chat. Grace adds `--resume <chat id>` |
| `fallback_shell` | `powershell.exe -NoLogo` | Starts in a Claude tab after its chat has ended |
| `ram_warn_mb` | `1024` | A tab's memory turns amber above this, red above twice this |
| `editor` | `code` | Your editor. `code` is Visual Studio Code. Empty: the app Windows uses |
| `open_files_in` | `grace` | Where Ctrl+click opens a file. `editor`: in your editor |
| `copy_on_select` | `false` | Copy as soon as you select |
| `vim`, `[vim_keys]` | `false`, empty | Vim keys, and your changes to them. See "Vim keys" above |
| `confirm_multiline_paste` | `true` | Ask before several lines are pasted into a shell |
| `cursor_blink` | `true` | The cursor blinks at Windows' speed, and stops after some seconds without typing |
| `restore_tabs` | `true` | Bring the tabs back at the next start |
| `notify_popup` | `true` | Windows popup when Claude finishes or needs you |
| `check_updates` | `true` | Look once a day if there is a newer Grace. `false`: never |
| `toolbar` | `true` | The bar under a Claude tab |
| `input_box` | `false` | Open Rich input in every Claude tab from the start |
| `status_in_grace` | `true` | Limits, model and context in Grace. `false`: your own status line in the chat. Counts for new chats |
| `limits_every` | `5` | Ask Claude for the limits of each account every so many minutes, without a chat. `0`: never, then they come only with a chat |
| `instant_typing` | `true` | Show typed letters before Claude draws them |
| `chat_style` | `true` | Code boxes, bigger headings, dimmer tool calls. `false`: exactly what Claude draws |
| `thumbnails` | `true` | Small pictures at the right edge |
| `mouse_select` | `true` | A drag selects text, also when the program uses the mouse |
| `fast_symbols` | `true` | Keeps drawn symbols and emoji as small pictures. Set it to `false` if symbols look wrong |
| `voice_engine` | `auto` | The mic. `auto`: Whisper on your PC. The others are below |
| `voice_model` | `base.en` | `small.en` (488 MB) is better with accents and noise, but slower. It is downloaded when you click the mic |
| `voice_language` | empty | The language for Windows' online engine, like `en-IN` or `de-DE`. Empty: Windows' speech language |
| `voice_hold` | `true` | Hold Right Alt to talk |
| `own_console` | `true` | Uses the newer console part from Microsoft that Grace brings along. `false`: the one of your Windows. It loses letters of Hindi and other scripts, and the one of Windows 10 is too old for the mouse wheel in Claude. Counts after a restart |
| `devtunnel` | empty | Full path of `devtunnel.exe`. Empty: Grace looks for it |

**Other speech engines** for `voice_engine`:

- `offline`: Windows' old engine. It runs on your PC. On the PC it was tried on, it turned noise in the
  room into words.
- `modern`: Windows' online engine. **It sends your voice to Microsoft.**
- `windows`: the online engine, and the old one if that does not work.
- `win+h`: opens Windows' own voice typing window. What it sends is up to Windows.

**Let Claude work without asking.** Normally Claude asks before it runs something. Claude Code has an
option that skips these questions: `--dangerously-skip-permissions`. Grace does not use it unless you
write it into the settings yourself:

```toml
claude_command = "claude --dangerously-skip-permissions"

[[profiles]]
name = "Claude"
command = "claude --dangerously-skip-permissions"
```

Change the lines that are already there, or write it in Settings > New tabs. The first one is for chats you go on with, the second one for
new chats. Read [what this means](../SECURITY.md#skipping-claudes-questions) first: Claude can then
change and delete files and run commands without asking you.

## Command line

| Command | What |
|---|---|
| `grace.exe` | Starts Grace. If it is open already, a new tab opens in the same window |
| `grace.exe src\app.rs:42` | Shows a file, at that line |
| `grace.exe --resume <chat id>` | Goes on with a chat in a new tab |
| `grace.exe --send '<json>'` | Sends a command to the open Grace, see below |
| `grace.exe --install`, `--uninstall`, `--quiet` | See [Install, update, uninstall](#install-update-uninstall) |
| `grace.exe --dev` | A separate test copy, for people who work on Grace. See [DEVELOPING.md](DEVELOPING.md) |

## Scripts: the local pipe

Your own scripts can control Grace. Use `grace.exe --send '<json>'`, or write one line of JSON to the
Windows pipe `\\.\pipe\grace-<your user name in small letters>` and read one line back. Other PCs and
other users of this PC cannot use the pipe, but every normal program that runs as you can: read
[SECURITY.md](../SECURITY.md#the-local-pipe).

`tab` counts from 1. Leave it out for the open tab.

| Command | What |
|---|---|
| `{"cmd":"list"}` | All tabs with title, status, memory and chat id. Also speed numbers: `frame_avg_ms`, `frame_max_ms`, `perf_ms` |
| `{"cmd":"new_tab","profile":"PowerShell","cwd":"C:\\"}` | New tab |
| `{"cmd":"new_tab","resume":"<chat id>"}` | New tab that goes on with a chat |
| `{"cmd":"paste","tab":2,"text":"why?","image":true,"submit":false}` | Paste text, and the picture from the clipboard. `submit` presses Enter |
| `{"cmd":"send","tab":2,"text":"dir\r"}` | Send raw keys. `\r` is Enter |
| `{"cmd":"dump","tab":2}` | The text on the screen. `"styles":true` adds colours |
| `{"cmd":"selection"}` | The selected text |
| `{"cmd":"focus","tab":2}` | Go to a tab |
| `{"cmd":"split","tab":2,"vertical":true}` | Split to the right. `false`: down |
| `{"cmd":"join","tab":3,"into":1,"vertical":true}` | Put tab 3 next to tab 1. `false`: below it |
| `{"cmd":"detach","tab":1}` | The pane you used last in tab 1 gets its own tab |
| `{"cmd":"zoom"}` | Show one pane in full size, and back |
| `{"cmd":"sleep","tab":2}`, `resume`, `refresh`, `close_tab` | The same as in the tab's menu |
| `{"cmd":"open_file","path":"C:\\x\\app.rs","line":42}` | Show a file. `{"cmd":"file"}` tells what is shown |
| `{"cmd":"open_dir","dir":"C:\\x"}` | Claude in that folder, in a new tab |
| `{"cmd":"finder","query":"webhook"}` | Search old chats. `{"cmd":"finder","pick":0}` opens the first one |
| `{"cmd":"diff","tab":2}` | Open Changes |
| `{"cmd":"scroll","to":"top"}` | `top`, `bottom`, or `"lines":-5` instead of `to` |
| `{"cmd":"import"}` | Bring in chats from other windows |
| `{"cmd":"limits"}` | The limits, as shown |

An example in Windows PowerShell, which needs `\"` for each quote. In PowerShell 7.3 or newer, write plain
quotes: `'{"cmd":"list"}'`.

```powershell
& "$env:LOCALAPPDATA\Programs\Grace\grace.exe" --send '{\"cmd\":\"list\"}'
```

There are more commands, for the tests. They are in [DEVELOPING.md](DEVELOPING.md#the-test-copy).

## Speed and memory

- Grace draws only when something changes. The cursor blinks softly for some seconds after the last
  key, then it stands still. Measured on 2026-11-04: blinking costs 0.8 to 2% of one processor core
  while it fades, 0.16% after it stops.
- Each pane keeps at most `scrollback_lines` old lines, and only the rows on the screen are drawn. So
  a long session costs the same as a short one. Measured on 2026-11-03: 20,000 printed lines, 10,000
  kept, 91 MB for the whole app.
- Rows, symbols and emoji are kept after they are drawn once. Measured on 2026-11-03 while text floods
  in: 2.8 ms for a picture of the window with plain text, 3.8 ms with coloured emoji.
- Once a second Grace reads the small status files that Claude Code writes. Every fourth second it
  lists the running programs for the memory numbers. It starts no program for that.
- The memory that grows in a long chat is inside Claude. **Refresh chat** or **Sleep** gives it back.

## When something goes wrong

- **The log** is `%APPDATA%\Grace\grace.log`. A crash writes its reason there. It can hold paths of
  folders on your PC, so read it before you send it to somebody.
- **"Claude Code is not on this PC yet"**: Grace did not find it. Install it from
  [its setup page](https://code.claude.com/docs/en/setup), then press Enter in the tab. If you have it
  already, type `claude --version` in a new PowerShell window. Claude Code has
  [a page for that](https://code.claude.com/docs/en/troubleshoot-install).
- **The mic says that the speech engine failed**: install
  [Microsoft's Visual C++ runtime](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist)
  (x64). The speech engine needs it. Many PCs have it already.
- **Windows 10: the mouse wheel does nothing in a chat, letters show twice or stay when you delete them.** Grace
  0.1.3 and older use the console of Windows, and the one of Windows 10 is too old for that. Take a newer Grace: it
  brings Microsoft's newer console along, and that should end both.
- **Symbols look wrong**: switch off Settings > Advanced > Fast symbols.
- **A program looks wrong in Grace, but not in Windows Terminal**: switch off Settings > Advanced > Microsoft's
  newer console, restart Grace, and please report it.
- **The settings seem to be ignored**: the file has a mistake. The settings (Ctrl+,) say where.
- **Report a problem** in the [issues](../../../issues). A security problem: see
  [SECURITY.md](../SECURITY.md).

Known gaps:

- "Refresh chat" does not wait until the old Claude has fully ended.
- Holding Right Alt does nothing while a file pane has the keyboard.
- Not tested by hand yet: dragging files in, typing in languages that need an input window (IME), and
  moving the window between screens with different scaling.
