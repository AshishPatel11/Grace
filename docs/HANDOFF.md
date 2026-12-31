# Handoff

For the agent (or person) who goes on with this work on another PC. State: 2026-12-31, branch
`claude-harness`. `main` has the same work.

- What Grace does: [README](../README.md) and [guide](GUIDE.md)
- What it wants to be: [PRODUCT.md](PRODUCT.md). What was turned down, and why: [PLAN.md](PLAN.md)
- How it is built and tested: [DEVELOPING.md](DEVELOPING.md)
- The website is a repo of its own, `grace-web`. It has its own `HANDOFF.md`.

## Where we are

Grace is out for everybody: free, open source, MIT. Release 0.1.4 is made on 2026-12-31, on
GitHub and in the Microsoft Store as "Grace Terminal".

| Part | State |
|---|---|
| Safe settings for a new PC: plain `claude`, a page when Claude Code is missing | Done, window tests |
| Installer inside `grace.exe` (`--install`, `--uninstall`, or its first start) | Done, window tests |
| Links: only web and mail links open, programs are shown in their folder | Done, window tests |
| MIT licence, licences of others, privacy, security, contributing | Done |
| New logo: the ring (`assets/logo/`) | Done |
| Test build on GitHub (`test.yml`) | Works |
| Release build on GitHub (`release.yml`) | Works: a version tag makes a draft release |
| Ctrl+V pastes files copied in Explorer | Done, window test t19 |
| Grace's own question boxes instead of Windows' (`src/dialog.rs`) | Done, t20 |
| The maximize button made the text blurry | Fixed, t21 |
| Vim keys (`src/vim*.rs`, `src/filevim.rs`; how they fit together is at the top of `src/vim.rs`) | Done, t22. Not tried yet with the real Claude on the screen |
| Git page (`src/git*.rs`), look in `docs/graph-options/H2-buttons.png` | Done, t24. Not tried yet: a real sign-in to a server, and "Let Claude write it" with the real Claude |
| "Update ready" in the sidebar (`src/update.rs`), option B in `docs/update-options/all-options.png` | Done, t23. The real Store part can only be tried with a newer version in the Store |
| Sleeping chat, new look: option B in `docs/sleep-options/all-options.png` (`src/sleep.rs`) | Done, window tests. How it came out: `docs/sleep-options/built/` |
| QR code on the sharing card in the website's look (`src/lightcode.rs`) | Done, t10. A real phone has to scan it once: the corner marks are rings, and OpenCV finds only square ones |
| Hindi and other scripts whose letters join (`src/script.rs`), Microsoft's newer console inside `grace.exe` (`src/console.rs`, `vendor/conpty`) | Done, t25. Also looked at with the real Claude and a stand-in server |
| Limits of every account without a chat (`src/usage.rs`) | Done, t13. Also tried with the real Claude and a stand-in server. It uses a question that Anthropic does not describe |
| The ☰ button instead of the arrow, settings inside Grace (`src/settings.rs`), all shortcuts on F1 (`src/keycard.rs`), the first page (`src/welcome.rs`) | Done, t26 and t27. Pictures to choose from: `docs/menu-options/all-options.png`. The user wants no more icons at the top and the old menu |
| Whole frames only: Claude marks its redraws (`CLAUDE_CODE_FORCE_SYNC_OUTPUT`, set in `src/pane.rs`), so the cursor does not flash while you type | Done, t28. Not with `own_console = false` |
| Website | Online |

## Start on the other PC

1. `git status` first. If something there is not committed, stop and ask the user.
2. `git fetch`, `git switch claude-harness`, `git pull`
3. Build and test. It needs Rust and the Visual Studio C++ build tools with the Windows SDK.

   ```powershell
   cargo build --release -j 4
   cargo test -j 4
   ```

   All 265 unit tests must pass. The window tests: `python tests/window/run_all.py`.
4. `.\target\release\grace.exe --install` puts it in the place of the installed Grace, also while that one runs.
   **Do not close or restart Grace yourself:** you may be running inside it, and closing it stops every chat.
   Ask the user to start it again when the chats are done.

Accounts and chats do not come along. The user adds the accounts there and signs in once for each.

## Open, in this order

1. **Memory of the sleeping page.** With it, Grace uses about 2.5 MB more at rest (46.6 against 44.2 MB) and
   about 4 MB more after some use. The cause is not found yet. Look at the pictures that `src/sleep.rs` and
   `src/gfx.rs` keep.
2. **Look at two moments by eye:** the last question of a sleeping chat that arrives a little late (it glides
   in), and the fade when a chat wakes.
3. **A picture for the README:** `docs/images/grace.png`, with example names only.
4. **Windows 10:** a user of 0.1.3 or older says: letters show twice, some stay when they delete them, a ":" goes
   missing, and the mouse wheel does nothing in a chat. These versions use the console of Windows, and the one of
   Windows 10 is too old: it does not pass on that Claude wants the mouse. Other terminals had the same and brought
   Microsoft's newer console along ([one of them](https://codeberg.org/GramEditor/gram/issues/705)). Grace does that,
   too, since 0.1.4. **Nobody tried 0.1.4 on Windows 10 so far.** If it is not better
   there, look in `grace.log` for "console: the newer one does not work here".
   **Try it on a clean PC, too:** a Windows user without Claude Code, a real download of the speech model.
5. **t24 stops at the conflict** (line 112) on one of the two PCs, with both consoles. Not looked into yet.
6. **The next release** ([how](DEVELOPING.md#a-release)). Only when the user says so. Later: apply to SignPath
   Foundation, which signs open-source programs for free. Until then Windows warns about the file.

## Promises to the user

- Grace never reads, copies or logs a login: not `.credentials.json`, not `.claude.json`, no tokens. Neither do you.
- Grace never changes the account by itself, also not when a limit is reached.
- No test uses real chats or real logins. A test starts Grace only through `tests/window/gt.py`.
- This repo is **public**: no real names of projects or accounts, no e-mail addresses, no paths with a user
  name, no pictures of the user's real window. Example names: Harbor, storefront, atlas-api, notes.
- Commit, push, publish and install only when the user asks. Use the author name and noreply address of the
  earlier commits.

## Taste

- Premium and calm, like Apple's own apps. Colour is a soft, see-through light that fades out. No bright or
  solid fills, no coloured bar along one side of a card. Not Claude's orange.
- Movement glides: 240 to 320 ms. No springs, no zooms, no tilt.
- The logo is flat. Glow and shadow are fine. No insects.
- For a new look, make 3 or 4 pictures first, as files, and let the user choose before you build.
- Speed is a feature: 1 to 2 ms for a frame, nothing drawn at rest, low RAM, no heavy crates.
- Ideas for new features: big tools the user works with by hand. Small add-ons and "Claude does it alone"
  ideas were both turned down.

The design kit `design-taste-frontend` (38 MB) is not in the repo. `skills-lock.json` names it.
