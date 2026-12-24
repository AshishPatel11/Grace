# What is built, and what is left out on purpose

Grace's aim: use Claude Code well from one light window, with several projects and several chats at once,
and with your work and private account side by side.

Rules for every step:

- Grace runs the real, unchanged `claude`. It never reads, copies or stores sign-ins.
- A frame takes 1 to 2 ms. Nothing is drawn while idle. No new heavy libraries.
- You choose the account. Grace never changes it by itself.

## Built

| What | How far it is tested |
|---|---|
| Projects: tabs group by project, a sidebar, a button to the next chat that needs you | Window tests, daily use |
| Files in a pane: Ctrl+P, colours, changes since the last commit. It shows files and does not edit them | Window tests, daily use |
| Several accounts at once: one Claude folder for each account (`CLAUDE_CONFIG_DIR`) | Window tests with made-up accounts |
| Move a chat to another account | Window tests. Tried with two real accounts on 2026-12-24 |
| A Chrome profile for each account | Window tests. Not tried with two real accounts yet |
| Limits, model and context in Grace (`src/limits.rs`) | Window tests. Not tried with several real accounts yet |
| Share a dev server with a link (`src/share.rs`) | Window tests with a stand-in. Tried with a real sign-in on 2026-12-24 |

Nothing bigger is planned right now.

## Left out on purpose

**The test for a new idea:** can you just ask Claude to do it? Then Grace does not need it. What counts is
the window itself, which Claude cannot do for you.

These were looked at and turned down. Please open an issue before you build one of them.

- **Claude can do it, or does it already:** a copy of the project for each chat, a lead chat that steers
  other chats, a queue for finished work, commit and push buttons.
- **Other tools do it better:** a file editor, a browser next to the chat, a panel for servers, a phone app
  (Claude Code has Remote Control).
- **It would replace the terminal:** our own chat screen in place of Claude's.
- **More to look at, not more done:** a kanban board, one list for the questions of all chats, the same
  task given to five agents.
- **It uses your limit without you seeing it:** hidden `claude -p` helpers in the background.
- **Too early:** anything on top of agent teams, which are still an experiment in Claude Code.
