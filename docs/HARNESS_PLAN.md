# Grace as a Claude harness: the plan

Goal: use Claude Code to its fullest from one light window, with several projects, several
accounts, and several chats at once.

Rules that stay true for every step:
- Grace runs the real, unchanged `claude`. It never reads, copies or stores login tokens.
- Frames stay around 1-2 ms. Nothing is drawn while idle. No new heavy libraries.
- You always choose the account. Grace never switches by itself when a limit is reached.

## 1. Projects (built, on branch `claude-harness`)
Tabs group by project on their own. Sidebar, "needs you" button, keys to jump between projects.

## 2. Open any file in Grace (built)
- Click a path in a chat, or Ctrl+P and type part of a name: the file opens in a pane.
- Line numbers, colours, search, select and copy. It refreshes when Claude changes the file.
- Pictures show in Grace. PDF and Office files open in their own app.
- First version only reads. Small edits come after that.

## 3. Several accounts at once (built, not tried with two real accounts yet)
- One Claude folder per account (`CLAUDE_CONFIG_DIR`). This is the way Anthropic's docs give.
- A project remembers its account. Each tab shows which account it uses.
- You sign in once per account, in Claude's own login screen.
- To check: two real accounts working next to each other.

## 4. Move a chat to another account (built, not tried with two real accounts yet)
- Right-click a chat > Continue with account > pick one. Grace asks first, then restarts the
  same chat under the other account.
- All accounts share one chat history folder, so every chat is found from every account.
- The first message after a move reads the whole chat again, so it costs more of the limit.
- To check: with two real accounts. If Claude refuses the same chat, its own "copy and
  continue" does the job (a copy with a new id).

## 5. Claude in Chrome with several accounts (built, not tried with two real accounts yet)
- The extension must be signed in to the same account as the chat. One Chrome profile cannot
  serve two accounts at once.
- Plan: one Chrome profile per account, all open together. To check with real accounts.
- Do not sign out of the extension: that deletes its saved shortcuts and scheduled tasks.

## Later: features that get more out of Claude, best first
From research on 2026-12-22 (official docs, studies, user requests). None of it is tested in
Grace yet; sizes are guesses. The main finding: writing code is no longer the slow part,
checking it is. So the best features make checking faster.

1. **Comment on lines in the Changes view**, then send all comments to Claude at once. Medium.
2. **Run the project's checks when Claude stops**; failures go back to Claude. Off until you
   turn it on for a project (a `Stop` hook). Small to medium.
3. **"What changed since I last looked"** for each chat: files, checks run, Claude's last
   message. Medium.
4. **Limits left for each account, context used for each chat** (status line data; your own
   status line must keep working). Small.
5. **"This chat has gone cold"**: after about an hour idle the next message reads the whole
   chat again and costs more. Say so before you send it. Small.
6. **Warn when two chats change the same folder**, with a button for a separate copy
   (`claude --worktree`). Small for the warning, medium for the copies.
7. **Fresh review with one click** (sends `/code-review`). Small.
8. **New task form**: goal, "done when", effort, saved prompts. Medium.
9. **Pull request and CI badge** on a chat (`gh pr checks`). Medium.
10. **Continue in a fresh chat** with a hand-over file you can edit first. Small.

Also wanted: idle chats go to sleep by themselves (off until you turn it on).

Not worth it: one prompt to several chats (more to check), notes and to-dos (a file in the
project works), dollar cost as a main number (only an estimate on a subscription).
