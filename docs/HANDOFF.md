# Handoff: Grace as a Claude harness

For the agent (or person) who goes on with this work on another PC. State on 2026-12-22,
branch `claude-harness`. `main` does not have this work yet.

- What Grace does and how to use it: `README.md`
- What it must be and the binding rules: `PRODUCT.md`
- What is built and what comes next: `docs/HARNESS_PLAN.md`

## Job 1: update Grace on this PC

An older Grace is probably installed here. Replace it with this version.

1. **Look first.** In PowerShell:

   ```powershell
   Get-CimInstance Win32_Process -Filter "Name='grace.exe'" | Select ProcessId, ExecutablePath, CreationDate
   dir "$env:LOCALAPPDATA\Programs\Grace", "$env:LOCALAPPDATA\Programs\PulseTerm" -ErrorAction SilentlyContinue
   ```

   Grace was called PulseTerm before. If only the `PulseTerm` folder is there, install into
   `Programs\Grace` and make a new Start menu shortcut. The new Grace moves the old settings
   by itself at its first start.
2. **Get the code.** `git status` first: if there are changes that are not committed, stop and
   ask the user. Then `git fetch`, `git switch claude-harness`, `git pull`.
3. **Build and test.** This needs Rust and the Visual Studio C++ build tools (with the Windows
   SDK). The first build takes about 4 minutes.

   ```powershell
   cargo build --release -j 4
   cargo test -j 4
   ```

   All 167 unit tests must pass. 6 "never used" and "unreachable" warnings are known.
4. **Put it in place.** This also works while Grace runs, because Windows lets you rename a
   running program. Pick another name if `grace.before.exe` is already there.

   ```powershell
   $g = "$env:LOCALAPPDATA\Programs\Grace"
   mkdir $g -Force | Out-Null
   if (Test-Path "$g\grace.exe") { Rename-Item "$g\grace.exe" "grace.before.exe" }
   copy target\release\grace.exe, target\release\grace.pdb $g
   if (Test-Path "$env:APPDATA\Grace\session.json") { copy "$env:APPDATA\Grace\session.json" "$env:APPDATA\Grace\session.before.json" }
   ```

5. **Do not close or restart Grace yourself.** You may be running inside it, and closing it stops
   every chat in it. Ask the user to wait until the chats are done, close the window with ×, and
   start Grace from the Start menu. Starting it while the old one runs only adds a tab to the old
   window.
6. **Check.** The Projects sidebar is on the left and the old tabs are back, asleep. Enter in a
   tab continues its chat. To go back: rename `grace.before.exe` to `grace.exe`.

Accounts and chats do not come along from another PC. The user adds the accounts here again
(⌄ next to + > Accounts > Add account…) and signs in once for each.

## Job 2: what only the user can test

Nobody has tried these with two real logins yet. Everything was tested with stand-ins.

1. Two accounts working at the same time. `/status` in a chat shows which account it uses. The
   sign-in page takes the account the browser is signed in to, so check it before approving.
2. Right-click a tab > Continue with account. Does Claude accept the same chat under the other
   account? If it refuses, Claude's own "copy and continue" is the way out.
3. One Chrome profile per account (Accounts > the account > Chrome profile), with the extension
   signed in to that account. Then `/chrome` in one chat of each, and both open example.com at
   the same time. **Never tell the user to sign out of the extension in a profile they use:**
   that deletes its saved shortcuts and scheduled tasks.
4. Sharing a dev server with a link: install the tool from the card, sign in, open the link on a
   phone. Private first, then "Anyone with the link", then Stop: the link must be dead.

## Then: the next features

`docs/HARNESS_PLAN.md`, section "Next: the big ones", best first. The older, smaller ideas were
turned down as too basic. Ask the user before starting a big one.

## Promises to the user (do not break them)

- Grace never reads, copies or logs a login: not `.credentials.json`, not `.claude.json`, no
  tokens. Neither do you.
- Grace never changes the account by itself, also not when a limit is reached.
- Grace asks before it moves a chat to another account. A chat never runs twice.
- No test uses real chats or real logins.
- This repo is **public**: no real names of projects or accounts, no e-mail addresses, no paths
  with a user name, no pictures of the user's real window.
- Commit and push only when the user asks. Use the author name and noreply address of the
  earlier commits.

## How it must look and feel

The user wants it premium and calm, like Apple's own apps.

- Colour is a soft, see-through light that fades out. No bright fills, no solid blocks. The user
  turned down two versions for that: "distracting or bright", then "too solid".
- The limits are option 2, "Rings", in `docs/limits-options/all-options.png`. How it came out:
  `docs/limits-options/built.png`.
- The chosen sidebar is option 1, "light from the icon", in
  `docs/sidebar-options/calm-colours.png`. How it came out: `docs/sidebar-options/built.png`.
- Movement glides: 240-320 ms, colour about 160-180 ms. No springs, no zooms, no tilts.
- No coloured bar along one side of a card. Small text has a contrast of at least 4.5 to 1.
- For a new look, make 3 or 4 pictures first, as files, and let the user choose before you build.
- The design skill that was used is named in `skills-lock.json`. It is not in the repo (38 MB).
- Speed is a feature: 1-2 ms for a frame, nothing drawn at rest, low RAM, no heavy crates.
  (The cursor blinks softly for 5 seconds after the last key. Then it is still.)

## The new parts of the code

| File | What |
|---|---|
| `src/projects.rs` | Which project a tab belongs to, names, order, the nine colours (`SKINS`) |
| `src/sidebar.rs` | The panel. Sizes are pairs (calm card, open card); `at(pair, b)` blends them while a card grows |
| `src/fileview.rs`, `filetext.rs`, `syntax.rs` | A file in a pane; its text, wrapping and search; its colours |
| `src/filefind.rs` | Ctrl+P |
| `src/accounts.rs` | Accounts, and moving a chat to another one |
| `src/chrome.rs` | A Chrome profile for each account |
| `src/share.rs`, `src/sharecard.rs` | Sharing a dev server with a link (Microsoft's dev tunnels), and its card |
| `src/saver.rs` | Keeps the open tabs on disk while Grace runs. Only one Grace writes |
| `src/menu.rs` | Every menu. The code that knows the actions writes plain lines (`Deferred::Menu`); this turns them into a card |
| `src/limits.rs` | Claude's status in Grace: `grace --status` (what Claude runs), the limits of every account in the sidebar; model, context, pace, network and last commit in the bar under a tab |
| `src/gfx.rs` | Drawing: `glow`, `lit_edge`, `app_icon` (cached picture), `grain` (hides rings in dark blends) |

Good to know:

- A test starts Grace only with `gt.start()` or `gt.launch()`. Started any other way from inside
  Claude, it uses the real settings and the real Claude.
- A program that ends is reported with its process id: its pane can run another one by then.
- An account is a folder (`CLAUDE_CONFIG_DIR`). Extra accounts share the chats, skills, agents and
  commands through folder links. Only a short list of harmless settings is copied (`COPIED`).
  Hooks, plugins, the status line and keys are left out on purpose.
- The window's own thread never asks the disk about a path that can be on a network drive. That
  can take 20 seconds.
- Nothing in the sidebar moves while a mouse button is down. The card grows when it is let go.
- Claude mixes the settings file Grace gives it (`claude-status.json`) with the user's own, key by
  key. So a timer in the user's `statusLine` would count too, and the file sets its own. An empty
  status line still takes one row; no way around it was found (Claude Code 2.1.357).
- `set_scale`, the clock of a tab and more can be driven through the pipe in `--dev` (see
  "Testing a new build" in the README).

## Tests

- `cargo test`: 167 tests.
- `python tests/window/run_all.py`: real windows, driven through the test copy's pipe. Needs
  Python 3 with Pillow (`pip install pillow`), and a release build. See `tests/window/README.md`.

## Known and not fixed

- "Refresh chat" starts the chat again without waiting until the old Claude has ended. Moving a
  chat to another account does wait.
- Right Alt (talk) does nothing while a file has the keyboard.
- Once, an older build drew 115 frames in 2 seconds at rest. 74 more tries did not show it again.
  The real mouse over the test window is the likely cause. Keep an eye on the numbers of `idle`.
- `"sleep"` is in the pipe commands twice (`src/app.rs`). Both do the same; the second is never
  reached.
