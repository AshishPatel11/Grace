# How Grace is built

For whoever changes the code. First read the rules in [CONTRIBUTING.md](../CONTRIBUTING.md) and what Grace
wants to be in [PRODUCT.md](PRODUCT.md). What it does is in the [guide](GUIDE.md), and what is left out on
purpose in [PLAN.md](PLAN.md).

- [Build](#build)
- [How it works](#how-it-works)
- [Where things are](#where-things-are)
- [Good to know](#good-to-know)
- [The test copy](#the-test-copy)
- [Tests](#tests)
- [A release](#a-release)
- [The Microsoft Store](#the-microsoft-store)
- [Look and movement](#look-and-movement)
- [Known and not fixed](#known-and-not-fixed)

## Build

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools with the Windows SDK (for `rc.exe`,
which puts the icon into the file).

```powershell
cargo build --release     # the first time takes some minutes
cargo test
```

- The result is `target\release\grace.exe`, one file. Keep `grace.pdb` next to it: then a crash in the log
  has line numbers.
- `.cargo/config.toml` holds settings that every build needs. A `RUSTFLAGS` variable would switch them off.
- The icon: change and run `python assets/make_icon.py` (needs Pillow and Microsoft Edge), then build again.
- After a change of `Cargo.lock`: `python docs/make_licenses.py`.
- `.\target\release\grace.exe --install` puts your build in the place of the installed Grace, also while
  that one runs. Close and start Grace when it suits you.

## How it works

- **The terminal** is `alacritty_terminal`. It reads the codes that programs send and keeps the grid of
  letters. Microsoft's ConPTY runs the program behind it: a newer one than Windows has, carried inside
  `grace.exe` (`console.rs`, `vendor/conpty`).
- **Hindi, Thai and other scripts whose letters join** are drawn word by word (`script.rs`).
- **Drawing** is Direct2D and DirectWrite, on the window's own thread, only when something changed. Each row
  keeps its shaped text and is shaped again only when it changes. Lines and boxes are drawn by hand, so
  that they join between rows.
- **Watching** is one background thread (`procmon.rs`). Every second it reads Claude's small status files.
  Every fourth second it lists the running programs for the memory numbers. It starts none.
- **Closing**: the programs of a tab run in a Windows "job". Closing the job stops all of them at once.
- **Accounts**: an account is a folder (`CLAUDE_CONFIG_DIR`). Extra accounts share chats, skills, agents and
  commands through folder links. Only a short list of harmless settings is copied (`COPIED`). Hooks,
  plugins, the status line and keys are left out on purpose.
- **Limits**: Claude runs `grace --status` as its status line command. That passes what Claude tells it to
  the open window through the local pipe. For accounts without a chat, `usage.rs` starts Claude without a
  window every few minutes and asks it "get_usage". Anthropic does not describe that question, so it can stop
  working with a new Claude: then the numbers get old, and nothing else happens. Read the top of `usage.rs`
  before you change that start: it must not run hooks, delete old chats or lose a login.

## Where things are

| Files in `src` | What |
|---|---|
| `main.rs`, `app.rs` | Start and window. Tabs, panes, keys, mouse, saved tabs, the commands of the pipe |
| `pane.rs`, `console.rs`, `layout.rs`, `input.rs` | One terminal and its program. Microsoft's console part. Split panes. Special keys |
| `render.rs`, `gfx.rs`, `script.rs`, `theme.rs` | Painting the window. Scripts whose letters join. Drawing helpers (`glow`, `lit_edge`, `app_icon`). Colours |
| `titlebar.rs`, `sidebar.rs`, `toolbar.rs` | Tabs in the title bar, the projects on the left, the bar under a tab |
| `projects.rs` | Which project a tab belongs to. Names, order, colours (`SKINS`) |
| `menu.rs`, `linkmenu.rs` | Every menu. The code that knows the actions gives plain lines, this makes the card |
| `chat.rs`, `thumbs.rs`, `images.rs`, `preview.rs` | How Claude's chat looks: code boxes, headings, small pictures |
| `links.rs`, `selmem.rs`, `predict.rs`, `blink.rs`, `fade.rs` | Links under the mouse, selecting while the chat scrolls, instant typing, the cursor, fades |
| `compose.rs`, `composebox.rs`, `ask.rs` | Rich input. "Ask Claude about this" |
| `voice.rs`, `whisper.rs` | The mic. The download and the speech engine |
| `fileview.rs`, `filetext.rs`, `syntax.rs`, `filefind.rs` | A file in a pane, its text and colours, Ctrl+P |
| `changes.rs`, `diffview.rs` | What changed in the git folder |
| `git.rs`, `gitview.rs`, `gitplace.rs` | The Git page: running git and the lines of the graph, the page, and where it stands |
| `finder.rs`, `folders.rs` | Search over old chats. Claude in another folder |
| `accounts.rs`, `chrome.rs`, `limits.rs`, `usage.rs` | Accounts and moving a chat, Chrome profiles, limits and model, asking for limits without a chat |
| `share.rs`, `sharecard.rs`, `lightcode.rs` | Sharing a dev server, its card, the QR code on it |
| `update.rs` | Looks for a newer Grace: the row in the sidebar and its card |
| `settings.rs`, `keycard.rs` | The settings inside Grace: one table says what there is. All shortcuts (F1): one table, too |
| `setup.rs`, `welcome.rs`, `missing.rs` | The installer inside `grace.exe`. The first page of a new Grace. What a tab shows when Claude Code or git is not there |
| `sleep.rs` | The page of a sleeping tab, and what you asked last in its chat |
| `config.rs`, `saver.rs` | Settings. The open tabs on disk |
| `ipc.rs`, `procmon.rs`, `win.rs` | The local pipe. The watching thread. Small Windows helpers |

Each file says at its top what it does and why.

## Good to know

- A new setting needs a field in `config.rs` and a line in `PARTS` (`settings.rs`). A new shortcut needs a line in
  `ALL` (`keycard.rs`) and in the guide. Unit tests fail when one is forgotten.
- The window's own thread never asks the disk about a path that can be on a network drive. That can take
  20 seconds.
- A program that ends is reported with its process id: its pane can run another one by then.
- Nothing in the sidebar moves while a mouse button is down. The card grows when it is let go.
- Claude mixes the settings file that Grace gives it (`claude-status.json`) with the user's own, key by key.
  So a timer in the user's `statusLine` would count too, and Grace's file sets its own. An empty status line
  still takes one row. No way around that was found (Claude Code 2.1.357).
- Claude Code draws links and struck-through text only for terminals it knows by name. So Grace sets
  `FORCE_HYPERLINK=1` and `CLAUDE_CODE_FORCE_STRIKETHROUGH=1` for its tabs.
- For the same reason Claude Code does not mark its redraws as whole frames in Grace, and then half of one can be
  drawn. So Grace sets `CLAUDE_CODE_FORCE_SYNC_OUTPUT=1`, but only with its own console: the one of Windows mixes
  the marks up. After 150 ms without the end mark, the terminal library shows what is there.
- Claude Code turns its full-screen view off after two starts that did not finish. Closing a tab while Claude
  still starts counts as one.

## The test copy

`grace.exe --dev` starts a separate copy: its own window ("Grace (test copy)"), its own settings folder
(`%APPDATA%\Grace-dev`) and its own pipe (`\\.\pipe\grace-dev-<user>`). It opens behind other windows and
never takes the keyboard. With `--install` it uses a folder, shortcut and app entry of its own
("Grace-dev"). Send it commands with `grace.exe --dev --send '<json>'`.

It knows all commands from the [guide](GUIDE.md#scripts-the-local-pipe), and these for tests:

| Command | What |
|---|---|
| `{"cmd":"type","text":"…"}`, `{"cmd":"key","vk":13,"shift":true}` | Type, press a key |
| `{"cmd":"mouse","do":"down","x":10,"y":10}` | `down`, `move`, `up`, `wheel` |
| `{"cmd":"box"}`, `{"cmd":"boxhit","x":10,"y":10}` | Rich input: text, cursor, selection |
| `{"cmd":"dump","styles":true}` | The screen with colours, and what the chat look found |
| `{"cmd":"find_file"}`, `{"cmd":"file"}` | Ctrl+P, and the open file |
| `{"cmd":"side"}`, `{"cmd":"limits","open":true}`, `{"cmd":"status"}` | The sidebar, the limits, the bar |
| `{"cmd":"menu"}` | Which menu is open. Test copy only |
| `{"cmd":"menu_pick","menu":"pane","label":"…"}` | Pick a line of a menu. Test copy only |
| `{"cmd":"link","x":10,"y":10,"label":"Copy"}` | Click a link and pick from its menu. Test copy only |
| `{"cmd":"scale","to":1.5}` | Another screen scaling. Test copy only |
| `{"cmd":"share","do":"open","port":3000}` | The share card. Also `"do":"click","button":"Copy"` and `"do":"age","port":3000,"secs":31`. Test copy only |
| `{"cmd":"voice","wav":"C:/say.wav"}` | The mic listens to a file. `wav` works in the test copy only |
| `{"cmd":"voice_hold","down":true}`, `{"cmd":"voice_state"}`, `{"cmd":"voice_heard","text":"…"}` | Right Alt, what was heard, pretend it heard something |

`GRACE_UPDATE` plays the answer to "is there a newer Grace?" (see the top of `update.rs`). The test copy never
asks for real.
`GRACE_DEVTUNNEL` names a stand-in for the sharing tool. Then nothing opens or is copied for real.
`grace --dev --status` with Claude's JSON on its input is what Claude itself runs. `GRACE_PANE` says for which
pane.

## Tests

- `cargo test`: the unit tests. All must pass.
- `python tests/window/run_all.py`: real windows of the test copy, driven through its pipe. Needs Python 3
  with Pillow, and a release build. See [tests/window/README.md](../tests/window/README.md).
- A window test starts Grace only with `gt.start()` or `gt.launch()`. Started any other way from inside
  Claude Code, Grace would use your real settings and the real Claude.
- No test uses real chats or real sign-ins.

## A release

1. Put the new version in `Cargo.toml`. Run the unit tests and the window tests on your own PC.
2. Push a tag with the same version, like `v0.2.0`. GitHub then builds `grace.exe`, makes its SHA-256 file and
   puts both in a draft that nobody else sees ([release.yml](../.github/workflows/release.yml)).
3. Try the file from the draft, write what is new, and publish it. Everybody's Grace shows the first four
   lines that begin with "- " on its update card, so keep them short and simple.

Every push and pull request runs the unit tests and a release build
([test.yml](../.github/workflows/test.yml)). It also checks that `grace.exe` needs only Windows' own files.

## The Microsoft Store

The Store has the same `grace.exe`, in a package. What Grace does differently there is in
[store.rs](../src/store.rs). The Store signs the package, so Windows shows no warning.

1. Take the `grace.exe` that GitHub built (your own build has your Windows user name in it). Put its path in
   `GRACE_EXE` and run `python packaging/store/pack.py`. It makes `target/store/Grace-…-x64.msix`.
   When GitHub has no free machine: 0.1.4 in the Store was built on the owner's PC, from the commit of the tag.
   `--remap-path-prefix` took the user name out. Give it with `cargo --config`, in
   `target.x86_64-pc-windows-msvc.rustflags`. A `RUSTFLAGS` variable would switch off `.cargo/config.toml`.
   Then look for your user name in the file, and run `.github/check-exe.ps1`.
2. The names in `packaging/store/identity.json` come from Partner Center (Grace > Product identity).
   They are not secret.
3. Upload the file in Partner Center. The texts for the page are in
   [listing.md](../packaging/store/listing.md).

A Store version cannot begin with 0, so the first number is one higher there: 0.1.0 is 1.1.0.

**Try it on your own PC.** Switch on Developer Mode in Windows' settings. Then, in PowerShell:
`Add-AppxPackage -Register target\store\app\AppxManifest.xml`. That starts nothing. The test copy is
`grace.exe --dev`, with the full path `%LOCALAPPDATA%\Microsoft\WindowsApps\grace.exe`. To remove it:
`Get-AppxPackage AshishPatel.GraceTerminal | Remove-AppxPackage`.

## Look and movement

- Colour is a soft, see-through light that fades out. No bright fills and no solid blocks.
- Movement glides for 240 to 320 ms. Colour takes about 160 to 180 ms. No springs, zooms or tilts.
- No coloured bar along one side of a card. Small text has a contrast of at least 4.5 to 1.
- For a new look, show pictures of three or four versions first, then build one.
  [Here](limits-options/all-options.png) is how that was done for the limits (option 2 was built).

## Known and not fixed

- "Refresh chat" starts the chat again without waiting until the old Claude has ended. Moving a chat to
  another account does wait.
- Right Alt (talk) does nothing while a file has the keyboard.
- Not tested by hand: the Windows popup, dragging files in, typing in languages that need an input window
  (IME), moving the window between screens with different scaling.
- Once, an older build drew 115 frames in 2 seconds at rest. 74 more tries did not show it again. The mouse
  over the test window is the likely cause. Keep an eye on the numbers of the `idle` test.
- Once, an early build ended without a reason while 20,000 lines were printed and the PC's memory was 98%
  full. Three more tries did not show it again. A crash now writes its reason into the log.
- Bengali, Tamil and Malayalam: Claude gives a few vowel signs (like "া") a column, the terminal library does
  not. All letters are there, but such a word can look a little narrow, with a wide gap behind it.
- `"sleep"` is in the pipe commands twice (`app.rs`). Both do the same. The second one is never reached.
