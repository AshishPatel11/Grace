# Handoff

For the agent (or person) who goes on with this work on another PC. State: 2026-12-24, branch
`claude-harness`. `main` does not have this work yet.

- What Grace does: [README](../README.md) and [guide](GUIDE.md)
- What it wants to be: [PRODUCT.md](PRODUCT.md). What was turned down, and why: [PLAN.md](PLAN.md)
- How it is built and tested: [DEVELOPING.md](DEVELOPING.md)
- The website is a repo of its own, `grace-web`. It has its own `HANDOFF.md`.

## Where we are

Grace is being made ready for everybody: free, open source, MIT.

| Part | State |
|---|---|
| Safe settings for a new PC: plain `claude`, a page when Claude Code is missing | Done, window tests |
| Installer inside `grace.exe` (`--install`, `--uninstall`, or its first start) | Done, window tests |
| Links: only web and mail links open, programs are shown in their folder | Done, window tests |
| MIT licence, licences of others, privacy, security, contributing | Done |
| New logo: the ring (`assets/logo/`) | Done |
| Test build on GitHub (`test.yml`) | Works |
| Release build on GitHub (`release.yml`) | Written, not tried yet: it needs a version tag |
| Sleeping chat, new look: option B in `docs/sleep-options/all-options.png` (`src/sleep.rs`) | Done, window tests. How it came out: `docs/sleep-options/built/` |
| Website | Done apart from its open points, not online |

## Start on the other PC

1. `git status` first. If something there is not committed, stop and ask the user.
2. `git fetch`, `git switch claude-harness`, `git pull`
3. Build and test. It needs Rust and the Visual Studio C++ build tools with the Windows SDK.

   ```powershell
   cargo build --release -j 4
   cargo test -j 4
   ```

   All 190 unit tests must pass. The window tests: `python tests/window/run_all.py`.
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
4. **Try it on a clean PC:** Windows 10, a Windows user without Claude Code, a real download of the speech model.
5. **First release** ([how](DEVELOPING.md#a-release)). Only when the user says so. Before it: merge into `main`,
   and switch on private vulnerability reporting on GitHub. After it: apply to SignPath Foundation, which
   signs open-source programs for free. Until then Windows warns about the file.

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
