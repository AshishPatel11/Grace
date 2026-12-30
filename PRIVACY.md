# Privacy

This page says what Grace reads, writes and sends. It was checked against the code on 2026-12-30.

**In short:** Grace has no tracking, no statistics, no crash reports and no account. There is no server
of ours. Once a day it looks if there is a newer Grace. Every few minutes it lets Claude Code look how much of
your plan is used. You can switch both off. It never opens the files with your Claude sign-in.

Grace is only the window. **Claude Code runs inside it and talks to Anthropic**, as in any other
terminal. What it sends is described in
[Claude Code's own pages](https://code.claude.com/docs/en/data-usage). The same is true for every other
program you start in a tab.

## What leaves your PC

| What | When | How to stop it |
|---|---|---|
| **The question if there is a newer Grace.** It goes to `api.github.com`, which sees your IP address, as with every website you open. No name, no chat and nothing about you is sent along. Grace from the Microsoft Store asks Windows' Store service instead | Once a day, while Grace runs | `check_updates = false` in the [settings](docs/GUIDE.md#settings) |
| **The question how much of your plan is used.** Grace starts your Claude Code without a window, once for each account. Claude Code asks Anthropic, with its own sign-in, and renews that when it is old, as in every start. No message and nothing of your chats or files is sent, and it takes nothing from your plan. Grace gets only the numbers | Every 5 minutes for each account, only while you can see the limits in the sidebar and somebody uses the PC | `limits_every = 0` in the [settings](docs/GUIDE.md#settings) |
| **The speech model is downloaded.** Three files, about 160 MB, from `github.com` and `huggingface.co`. They see your IP address, as with every download. Nothing about you is sent along | Only when you click the mic button or press Ctrl+Shift+M and the files are not there yet. It happens once. The bigger model has 488 MB | Do not click the mic, or use Windows' own engine: `voice_engine = "offline"` |
| **A dev server you share.** What visitors ask for and what your server answers goes through Microsoft's servers. While you share, a tunnel with a random name is on your Microsoft or GitHub account for dev tunnels. The tool `devtunnel` sends its own usage data to Microsoft | Only after you click Share. "Anyone with the link" asks once more | Do not share, or click Stop sharing. It also stops when the tab or Grace closes |
| **Your voice**, but only with Windows' online speech engine | Only if you set `voice_engine` to `modern`, `windows` or `win+h`. The normal engine works on your PC | Keep `voice_engine = "auto"`, or use `offline` |
| **Paths on other computers.** When a path like `\\server\folder\picture.png` stands in a chat, Windows can contact that computer to look for the file. It can also sign in there with your Windows account | Only when you open it | Do not open it |
| **Your changes, for the words of a commit.** Claude Code gets the changes of the ticked files and sends them to Anthropic, like in a chat. It gets no tools, and the chat is not kept | Only when you click "Let Claude write it" | Write the words yourself |
| **Fetch, pull and push** on the Git page. Your own `git` talks to your own server | Only when you click it | Do not click it |
| **A link you open** | When you open it. Your browser does the rest | |

That is the whole list. How it was checked: Grace's code has no part that opens an internet connection.
The finished `grace.exe` does not load Windows' files for internet connections (`ws2_32`, `winhttp`,
`wininet`). It reaches the internet only through other programs: Windows' `curl` for the download
and the question for updates, Windows' Store service, Claude Code,
`devtunnel`, Windows' speech engine, and your browser.

## What Grace reads

| What | Why |
|---|---|
| Claude Code's list of running chats, `sessions` in its folder `.claude` | To show which chat works, waits or is done. Once a second |
| Claude Code's chat logs, `projects` in the same folder | Titles, code blocks, pasted pictures. The search over old chats reads all of them, when you open it |
| Claude Code's `settings.json` | To see if it runs full-screen, and to copy a short list of harmless settings when you add an account |
| The files of your project, and git's own files | To show files, changes, commits and branches. The Git page looks again every few seconds while you see it |
| Chrome's file `Local State` | The names of your Chrome profiles, for the menu that gives each account a profile. When you open a menu that shows them. Nothing else of Chrome is read |
| The clipboard | When you paste: text, pictures, and the paths of copied files. A copy of a pasted picture stays in memory, so that Grace can show it small |
| The microphone | Only while the mic is on: when you hold Right Alt, after you press the mic button, or when a program on your PC asks for it through the [local pipe](SECURITY.md#the-local-pipe) |
| Windows' lists of programs, open ports, memory and network speed | For the numbers and buttons on the tabs |

**Never opened:** `.credentials.json` and `.claude.json`, where Claude Code keeps your sign-in.

## What Grace writes

Everything stays on your PC, in your own user folder.

Grace from the Microsoft Store has the same files in a folder of its own:
`%LOCALAPPDATA%\Packages\<name of the package>\LocalCache`, with `Roaming\Grace` for the first list below
and `Local\Grace` for the speech model and, until it is text, what you said to the mic. Windows deletes that folder when you uninstall Grace. On its first
start it copies the settings of a normal Grace on the same PC.

**`%APPDATA%\Grace`**

| File | What is in it |
|---|---|
| `config.toml` | Your settings |
| `session.json`, `session.copy.json` | Your open tabs: folders, names, chat ids, open files |
| `projects.json` | Names, colours and order of the projects |
| `accounts.json`, `chat_accounts.json`, `removed_accounts.json` | The names of your accounts, their folders, and which chat uses which. No passwords and no sign-ins |
| `limits.json` | The last numbers of your plan limits |
| `update.json` | When GitHub was asked for a newer Grace, and its answer |
| `claude-status.json` | The small settings file that Grace gives to Claude Code for its status line |
| `recent_folders.json`, `recent_files.json` | The last 8 folders and 40 files |
| **`chat_index.json`** | **For the search over old chats: titles and parts of your chats as plain text**, up to 32 KB of your words and 32 KB of Claude's for each chat |
| `share_id` | A random name. Grace marks the tunnels it makes with it, so that it can find and delete its own |
| `run_only.json` | The folders where you chose "Only run it" |
| `grace.log` | Start times, errors, crashes. It can hold folder paths. Never what you say to the mic, and never a share link |

The index is made only when you open the search. If you delete a chat in Claude Code, its text stays in
the index until you open the search again. You can delete `chat_index.json` at any time.

**Other places**

- `%LOCALAPPDATA%\Grace\whisper`: the speech engine and its model.
- `%LOCALAPPDATA%\Grace\console`: a part of Windows Terminal, by Microsoft, that comes inside `grace.exe`. It
  passes the text of your programs on to Grace, on this PC only.
- `%TEMP%\grace-pasted-….png`: a picture you pasted, only when its program copied it as PNG alone. Claude
  Code needs a file then. Grace deletes it when you paste such a picture again, a day or more later.
- `%TEMP%\grace-voice-….wav`: what you said, while it is turned into text. Then it is deleted. If Grace
  crashes in that moment, the file stays.
- If you installed it: the program in `%LOCALAPPDATA%\Programs\Grace`, a shortcut in the Start menu, and
  Grace's line in Windows' list of apps (in the registry, only for your user).
- `.claude-<name>` in your user folder, for each account you add: its settings, and links to the chats,
  skills, agents and commands of your normal account. Claude Code keeps the sign-in of that account
  there. Grace does not delete this folder when you remove the account or uninstall Grace.

Grace does not change your normal Claude Code settings.

## Remove everything

1. Close Grace and uninstall it in Windows Settings. Tick "Also delete Grace's settings and saved tabs".
   Without the tick, the folder `%APPDATA%\Grace` stays, also with the search index of your chats.
2. If you never installed it: delete `%APPDATA%\Grace` and `%LOCALAPPDATA%\Grace` yourself.
3. If you added accounts: type `/logout` in a chat of each one. Then delete its folder `.claude-<name>`.
   **Be careful:** the folder holds links to your real chats (`projects`), and to `skills`, `agents`,
   `commands` and `rules`. Remove these links first. This command removes only the link, not the chats:
   `cmd /c rmdir "%USERPROFILE%\.claude-<name>\projects"`
4. If you shared a dev server: `devtunnel user logout`, and remove the tool with
   `winget uninstall Microsoft.devtunnel`.
