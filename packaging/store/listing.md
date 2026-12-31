# The page of Grace Terminal in the Microsoft Store

"Grace" was taken, so the app is called Grace Terminal there. In the window it is Grace.

Copy these texts into Partner Center. Every claim must be true: look at them again when Grace changes.

## Description

Grace needs Claude Code, a program by Anthropic that you install yourself, and an account for it. Grace is not made or endorsed by Anthropic.

Grace is a light terminal for people who keep several Claude Code chats open at once. All chats are in one window, sorted by project, and you see which one works, is done, or waits for you.

- Your memory back: put a chat to sleep and its programs stop. Press Enter and it goes on.
- Tabs that come back after a restart, and a search over all your old chats.
- Answers that are easier to read: code boxes with a Copy button, links to click, small pictures.
- Files next to the chat, at the right line, with what changed since the last commit.
- Talk instead of typing: hold Right Alt and speak English. Your PC makes the text itself.
- Your dev server one click away: open it in the browser, or share it with a private link.
- Work and private account side by side, each with its own sign-in.
- Git with a view: a graph of your commits, commit, push and pull, for every repo in the folder.
- Vim keys, if you want them: in chats, files and your own text. You can change every key.

PowerShell, Git Bash and Command Prompt work in it too.

Grace has no tracking, no statistics and no account. It is free and open source, with the MIT licence.

The answers in a chat come live from an AI (Claude) that runs in Claude Code. They can be wrong. Report a problem at https://github.com/AshishPatel11/Grace/issues

## Short description

A light terminal for Claude Code on Windows. Every chat in one window, sorted by project.

## What's new (0.1.6)

- Fixed: links to files with spaces in their folder or name work now, also when the path goes on in the next line.
- Small pictures show for image files with spaces in the name too.

## What's new (0.1.5)

- Fixed: while you type to Claude, the cursor no longer flashes or jumps, and letters no longer break for a moment. This happened most on a busy PC.

## What's new (0.1.4)

- Settings are inside Grace now: press Ctrl and the comma key.
- F1 shows all keyboard shortcuts on a drawn keyboard.
- A welcome page for the first start, and a clearer menu button next to the + button.
- The limits of all your accounts are in the sidebar, also without a chat.
- Grace brings Microsoft's newer console along. On Windows 10 it should bring back the mouse wheel in chats, and stop double letters.
- Hindi and other scripts show whole, also while you scroll.
- Git: show all branches in the graph, or only one.

## What's new (0.1.3)

- Git: a graph of your commits, commit, push, pull and branches, for every repo in the folder.
- Drag a tab into the page to put it beside or under another one.
- Grace tells you when an update is ready: a quiet row in the sidebar. You can switch it off.

## What's new (0.1.2)

- Works on Windows 10, version 2004 or newer.
- Ctrl+V pastes files that you copied in Explorer.
- Vim keys, off at first. The small arrow next to the + button turns them on.
- Questions like "Close this tab?" look like the rest of Grace.
- Fixed: the text looked stretched after a click on the maximize button.
- Fixed: old links from sharing a dev server are deleted, so sharing does not hit a limit.

## Search terms (at most seven, no names of other products)

terminal, console, command line, developer tools, tabs, projects, voice typing

## Fields

| Field | Value |
|---|---|
| Category | Developer tools |
| Price | Free |
| Website | https://grace.ashish-patel.dev |
| Support | https://github.com/AshishPatel11/Grace/issues |
| Privacy policy | https://github.com/AshishPatel11/Grace/blob/main/PRIVACY.md |
| Generative AI | Yes |
| Backup to OneDrive | No: Grace keeps parts of chats in its files, and PRIVACY.md says they stay on the PC |
| Age rating questions | All "No", but online content (AI answers) and offensive language "Yes" |
| Pictures | At least one, 1366 x 768 or bigger, with example names only |

## Notes for certification (only Microsoft reads this)

Grace is a terminal, like Windows Terminal. It shows the programs you start in its tabs.

- **runFullTrust:** a terminal has to start other programs (PowerShell, Git Bash, Command Prompt, Claude Code) with the rights of the user.
- **microphone:** only for "talk instead of typing", while the user holds the key or switched the mic on. The speech becomes text on the PC.
- **How to test it without Claude Code:** start Grace. The first page says that Claude Code is missing and where to get it. Press the button with three lines next to the + button on top and choose PowerShell. Type a command.
- **Microsoft's console:** grace.exe carries Microsoft's own console files (conpty.dll and OpenConsole.exe from the open source Windows Terminal project, signed by Microsoft) and unpacks them into its own app data folder, as other terminals do. Nothing is downloaded for that.
- **Download:** the first time the mic is used, Grace downloads the open source speech engine whisper.cpp and its model (about 160 MB) from github.com and huggingface.co, and checks each file with a fixed SHA-256 fingerprint. This is only for the voice typing that the description names.
- **Live generative AI:** the chats are made by Claude Code, a program of Anthropic that the user installs and signs in to. Grace only shows it, and makes no AI answers itself.
