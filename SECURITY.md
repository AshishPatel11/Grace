# Security

## Report a problem

Please do **not** open a public issue for a security problem. Report it privately:
[Report a vulnerability](../../security/advisories/new). You need a GitHub account.

Say what you did, what happened, and which version of Grace and Windows you use. Leave out
passwords, keys and private chats.

Grace is made in spare time. There is no reward and no promised time for an answer. Only the latest
release gets fixes.

## What Grace protects, and what it does not

Grace is a window for other programs. It does **not** put them in a safe box: Claude Code and everything
else in a tab can do on your PC what you can do. The files, the internet and your sign-ins are open to
them as in any other terminal.

- **Open only folders you trust.** When a tab is in a git folder, Grace runs `git` there to show changes
  and the last commit. A git folder can have its own settings, and git can start programs that are named
  there. A project you got with `git clone` does not bring such settings along. A folder that somebody
  sent you, with its hidden `.git` folder, can.
- **Look before you open a link or a file in a chat.** The text of a link can differ from where it goes.
  A normal click shows the full address in a menu. Ctrl+click opens it at once: only web and mail links,
  and files. A file that Windows would run (`.exe`, `.lnk`, `.vbs` and so on) is shown in File Explorer,
  not started. "Run this file" in the menu does start it.
- **Your sign-ins.** Grace never opens, copies or logs them. You sign in inside Claude Code itself.
- **The program is not signed yet.** Check the SHA-256 fingerprint, or build it yourself. See the
  [guide](docs/GUIDE.md#install-update-uninstall).

## Skipping Claude's questions

Normally Claude Code asks before it changes files or runs commands. Grace starts it that way.

Claude Code has an option, `--dangerously-skip-permissions`, that turns most of these questions off. You
can write it into Grace's settings yourself. Then:

- Claude changes and deletes files, runs commands and uses the internet without asking you.
- A text that Claude reads, on a web page or in a file, can try to give it orders. Nobody checks what
  Claude does then.
- Claude Code's makers say to use it only in a separate, closed environment, like a virtual machine. See
  [their page](https://code.claude.com/docs/en/permission-modes).

Grace does not make this option safer. If you are not sure, leave it off.

## The local pipe

Grace opens a Windows named pipe, `\\.\pipe\grace-<your user name>`. Your own scripts can control Grace
with it. There is no password and no setting to turn it off.

**Any normal program that runs as you can use it to:**

- type and paste into your tabs, press Enter, and so run commands or answer Claude's questions
- read the text on the screen and what you selected
- search your old chats
- turn on the microphone and get the words typed into a tab
- open, close and put to sleep tabs

A program that runs as you can already read your files and start commands. The pipe adds an easy way into
your open chats and your microphone. So do not run programs you do not trust, with or without Grace.

**Who cannot use it:** other PCs, other users of this PC, and programs with fewer rights than Grace, like
the part of a browser that shows a web page. If somebody else made a pipe with this name first, Grace does
not use it.

## Sharing a dev server

"Only me" asks for a sign-in with your own account. "Anyone with the link" lets everybody in who has the
link. A dev server is often open without a password and shows error pages with code. So share only what
others may see, and stop sharing when you are done. The link is made by Microsoft's dev tunnels, and the
traffic goes through Microsoft's servers.

## Downloads

Grace downloads one thing: the speech engine with its model, from GitHub and Hugging Face. Every file has
a fixed size and SHA-256 fingerprint in Grace's code. A file that does not match is thrown away and never
started.
