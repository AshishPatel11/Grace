# Grace

Grace, a light terminal for Claude Code on Windows. Free and open source.

![Grace with several chats open, sorted by project](docs/images/grace.png)

For developers who keep several Claude Code chats open at once, and lose track of them or run out of
memory. PowerShell, Git Bash and Command Prompt work in it too.

**Grace is not made or endorsed by Anthropic. It runs the Claude Code you installed yourself, and you sign in with your own account.**

## What you get

- **All chats in one window**, sorted by project. You see which one works, is done, or waits for you.
- **Your memory back.** Put a chat to sleep and its programs stop. Press Enter and it goes on.
- **Tabs that come back** after a restart or a crash, and a search over all your old chats.
- **Answers that are easier to read:** code boxes with a Copy button, links to click, small pictures.
- **Files next to the chat**, at the right line, with what changed since the last commit.
- **Talking instead of typing.** Hold Right Alt and speak English. Your PC makes the text itself.
- **Your dev server one click away:** open it in the browser, or share it with a private link.
- **Work and private account side by side**, each with its own sign-in.
- **Git with a view:** a graph of your commits, commit, push and pull, for every repo in the folder.
- **Vim keys, if you want them:** in chats, files and your own text. You can change every key.

Measured on 2026-11-03 on one laptop, idle, window in front: Grace itself used 58 MB of memory and
1.1% of one processor core. The programs in the tabs come on top of that.

## Install

You need 64-bit Windows and [Claude Code](https://code.claude.com/docs/en/setup). Grace is made and
tested on Windows 11. On Windows 10 use a version after 0.1.3.

1. Download `grace.exe` from the [latest release](../../releases/latest).
2. Start it. Windows will probably say **"Windows protected your PC"**, because Grace is not signed
   yet. If you trust the file, press **More info**, then **Run anyway**.
3. Grace asks: **Install**, or **Only run it**. It needs no admin rights.

To check the file first, compare its SHA-256 fingerprint with `grace.exe.sha256` on the release page:

```powershell
Get-FileHash .\grace.exe
```

Does Windows block it completely? See [the guide](docs/GUIDE.md#install-update-uninstall). You can
also [build it yourself](#build-it-yourself).

## First steps

1. Press the Windows key, type **Grace**, press Enter. The first page says if Claude Code is on your PC,
   and has a link to its setup page if not.
2. Press **Choose a folder** and pick your project. A chat opens there. **Ctrl+Shift+O** does it later.
3. Claude asks before it runs something. The sidebar shows which chat waits for your answer.
4. Right-click a tab to split it, rename it or put it to sleep. **Ctrl+,** opens the settings,
   **F1** shows all shortcuts.

## Uninstall

Close Grace, then: Windows Settings > Apps > Installed apps > Grace > Uninstall. Your settings and
saved tabs stay, unless you tick the box. Claude Code and your chats are not touched.

## Privacy

- No tracking, no account for Grace, no server of ours. Your chats and settings stay on your PC.
- The mic needs a speech model (about 160 MB, once). It is downloaded only when you click the mic. A dev
  server is shared only if you click.
- What Claude Code itself sends is up to Claude Code. All details: [PRIVACY.md](PRIVACY.md).

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools with the Windows SDK.

```powershell
cargo build --release
.\target\release\grace.exe
```

## More

- [Guide](docs/GUIDE.md): every feature, all shortcuts, all settings, scripts
- [Security](SECURITY.md): how to report a problem, and what to know before you use it
- [Contributing](CONTRIBUTING.md), and [how the code is built](docs/DEVELOPING.md)
- [MIT licence](LICENSE), and the [licences of the parts inside](THIRD-PARTY-LICENSES.md)
