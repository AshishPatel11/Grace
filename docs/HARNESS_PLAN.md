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

## Next: the big ones, best first

The first list (comments in the diff, auto-checks, limits, warnings, badges...) was turned down
as too basic on 2026-12-23. This one comes from new research on the same day: Orca, Warp,
Conductor, Cursor, Codex, Antigravity, Zed, Claude Desktop, the Claude Code docs and what heavy
users build for themselves. Nothing here is tested in Grace yet.

1. **A chat gets its own copy of the project.** Its own branch and folder (`--worktree`), `.env`
   copied, packages set up, its own port. **Try it** shows its work in your main folder and puts
   everything back after. Large. Most apps copy only the files and leave ports to you.
2. **A lead chat.** Give one chat the goal. It opens real tabs, gives each a part, waits, and
   comes back only with a question or a result. The sidebar shows who works for whom. Through a
   small MCP server in Grace (open, send, read, wait). Large. Wake it only for done, failed and
   question: an Orca user counted that notices caused 61% of the model calls.
3. **Point at the page.** The dev server opens beside the chat. Click something, write a note,
   add more, send all at once with a picture and the code behind it. Large with a page inside
   Grace (WebView2: measure its RAM first), medium with an extension in the account's Chrome.
4. **Landing queue.** Finished copies are brought together one at a time, with the project's
   check in between. A conflict goes back to the chat that wrote it. Large, needs 1.
5. **Decision desk.** Every question, plan and permission of all chats in one list, answered
   with one key. Through hooks. Medium. Open: does Claude's own dialog keep working meanwhile?

Built: the limits of every account in the sidebar, model and context under the chat
(`src/limits.rs`). Not tried with several real accounts yet.

Built: share a dev server with a link (`src/share.rs`, Microsoft's dev tunnels). Not tried with a real sign-in yet.

After that: "why is this line here?" (a line -> the chat and message that wrote it), a replay that
shows the finished work, chats that go on while Grace is closed, one task in several repos.

Do not build: a kanban board, the same task to five agents, our own chat screen in place of the
terminal, a phone app (Claude's Remote Control does that), anything on top of agent teams (still
experimental), a hidden `claude -p` for helpers (a user measured 1.8 times the limit use).
