# Window tests

They start Grace's test copy (`--dev`), click and type through its pipe, and read back what it
shows. Everything is made in `%TEMP%\grace-window-tests`: its own settings, small projects, and a
stand-in for Claude that talks to nothing. Your own Grace and your chats are not touched.

```powershell
cargo build --release
python tests/window/run_all.py          # all
python tests/window/run_all.py t5 t8    # some
```

Needs Python 3 with Pillow, git and Rust. `GT_EXE` points to another `grace.exe`. `GT_CONSOLE=windows` runs them
with the console of Windows, not the one inside `grace.exe`.

| Script | What |
|---|---|
| t1 | Opens 8 tabs in 5 projects and leaves the window open (for t2, t3, idle) |
| t2, t3 | Projects: clicks, drags, keys, a crowded strip, restart, closing a project |
| t4 | Files in a pane |
| t5 | Ctrl+P. `GT_BIG_REPO` = a git repo with 50,000 files adds the speed checks |
| t6 | Several accounts, moving a chat |
| t7 | Chrome profiles |
| t8, t9 | Sidebar: earlier bugs, growing cards, narrow, scrolled, 150% and 200% scaling |
| t10 | Sharing a dev server with a link, with a stand-in for Microsoft's tool: the card, every state, no program stays behind. Reads the QR code when OpenCV for Python is there |
| t12 | Saved tabs: closed while a chat works, ended by force, Windows shutting down, `/clear`, a damaged file, started again at once |
| t11 | Menus: mouse, keys, submenus, narrow windows, 150% scaling |
| t13 | Claude's status in Grace: the limits of five accounts, the bar under a tab with more and less room, a restart, asked without a chat, switched off |
| t14 | The Rich input box: Send by click and Enter, many lines, narrow, 150%, in a shell |
| t15 | The installer in `grace.exe`: the question, install, update while Grace runs, uninstall, quiet |
| t16 | First start: no Claude Code on the PC, no git, the speech model for the mic |
| t17 | Pictures stay free for other programs, paths to another PC, links that must not start something, planted DLLs |
| t18 | The page of a sleeping tab: chat, terminal, low and narrow panes, waking with Enter and a click, nothing drawn at rest |
| t19 | Ctrl+V: files copied in Explorer, screenshots, PNG only, text, something else. In Claude, a shell, the Rich input box and a file pane. It has a clipboard of its own, yours is not touched |
| t20 | Grace's own question box: every way to answer, and that nothing under it reacts |
| t21 | Maximize, restore and snap: the picture has the size of the window each time |
| t22 | Vim keys in a shell, in a program that fills the screen (`fake_tui.rs` scrolls like Claude), in files and in Rich input, and the list where you change them. On the same clipboard of its own as t19, so they run one after the other |
| t25 | Hindi, Thai and others: no letter gets lost, the table border stays in its column. The console part inside `grace.exe`: unpacked, changed by somebody, switched off, no place for it |
| t26 | The ☰ menu, the settings (what lands in the file, a broken file, search, small windows), all shortcuts |
| t27 | The first page of a new Grace, and when it comes back |
| t28 | Claude redraws while you type: only whole frames, the cursor never flashes. With the console of Windows it must see half ones |
| t29 | Links to files with spaces in the path, in one row and over two, and what a click offers |
| idle | Frames at rest and time per frame (only numbers) |
| t23 | The row "Update ready", its card, the dot, GitHub's answer and a played Store. Nothing asks the internet |
| t24 | The Git page: several repos, the graph, commit, push, pull, branches, a conflict, its place, a restart. Small repos of its own; the server is a folder |

- **Keep the mouse off the test windows.** They open behind the others, but the real mouse still
  counts when it is over one. A check that fails once and then passes is usually that.
- They count in pixels at 100%. `gt.start()` sets that, also on a screen that is set to 125%.
- Run them when the PC is not busy. A build at the same time makes the timing checks fail.
- Two runs at the same time (two copies of the repo): give one of them another name, `GT_RUN=-b`.
  Without it they close each other's windows.
- Pictures are in `%TEMP%\grace-window-tests\shots`. Look at them after a change in the look.
