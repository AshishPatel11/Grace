# Window tests

They start Grace's test copy (`--dev`), click and type through its pipe, and read back what it
shows. Everything is made in `%TEMP%\grace-window-tests`: its own settings, small projects, and a
stand-in for Claude that talks to nothing. Your own Grace and your chats are not touched.

```powershell
cargo build --release
python tests/window/run_all.py          # all
python tests/window/run_all.py t5 t8    # some
```

Needs Python 3 with Pillow, git and Rust. `GT_EXE` points to another `grace.exe`.

| Script | What |
|---|---|
| t1 | Opens 8 tabs in 5 projects and leaves the window open (for t2, t3, idle) |
| t2, t3 | Projects: clicks, drags, keys, a crowded strip, restart, closing a project |
| t4 | Files in a pane |
| t5 | Ctrl+P. `GT_BIG_REPO` = a git repo with 50,000 files adds the speed checks |
| t6 | Several accounts, moving a chat |
| t7 | Chrome profiles |
| t8, t9 | Sidebar: earlier bugs, growing cards, narrow, scrolled, 150% and 200% scaling |
| idle | Frames at rest and time per frame (only numbers) |

- **Keep the mouse off the test windows.** They open behind the others, but the real mouse still
  counts when it is over one. A check that fails once and then passes is usually that.
- Run them when the PC is not busy. A build at the same time makes the timing checks fail.
- Pictures are in `%TEMP%\grace-window-tests\shots`. Look at them after a change in the look.
