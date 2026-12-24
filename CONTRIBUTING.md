# Contributing

Thank you for looking. Bug reports, small fixes and clear questions are welcome.

## Before you start

- **A bug:** open an [issue](../../issues). Say what you did, what you saw, and your Windows version. Add
  lines from `%APPDATA%\Grace\grace.log` if they help. Read them first: they can hold folder paths.
- **A security problem:** do not open an issue. See [SECURITY.md](SECURITY.md).
- **A new feature:** open an issue first, before you write code. Grace stays small on purpose.
  [docs/PLAN.md](docs/PLAN.md) lists what it will not do, and why.

## Build and test

You need Windows, [Rust](https://rustup.rs) and the Visual Studio C++ build tools with the Windows SDK.
The first build takes some minutes.

```powershell
cargo build --release
cargo test
```

Try your build in a test copy. It has its own window and its own settings, so your real Grace stays as
it is:

```powershell
.\target\release\grace.exe --dev
```

If you changed something you can see or click, run the window tests too:
[tests/window/README.md](tests/window/README.md). How the code is built is in
[docs/DEVELOPING.md](docs/DEVELOPING.md).

## The rules that matter

1. **Light.** A frame takes 1 to 2 ms, memory stays low, and no heavy libraries come in. Say in your pull
   request what you measured.
2. **Nothing is drawn while idle.** No animation that goes on by itself, no timer that redraws. No program
   is started again and again in the background.
3. **No sign-ins, ever.** Grace does not open, copy, store or log `.credentials.json`, `.claude.json`,
   tokens or keys. It does not change the account by itself.
4. **Grace runs the real, unchanged `claude`.** It is not made by Anthropic and must not look as if it
   were: no Anthropic or Claude logos, and no "Claude" in our name.
5. **Nothing new leaves the PC** without a click from the user and a line in [PRIVACY.md](PRIVACY.md).
6. **No private data in the repo.** No real names of people or projects, no e-mail addresses, no paths with
   a user name, no screenshots of a real window. Tests use made-up chats and accounts only.

## Your pull request

- One thing for each pull request, with a test if it can have one.
- Simple English in the code comments and in the texts on screen. Short sentences. Say why, not only
  what.
- If you change `Cargo.lock`, run `python docs/make_licenses.py`. It writes
  [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md) again.
- If you change what a user sees, change [docs/GUIDE.md](docs/GUIDE.md) too.

Your work comes under the [MIT licence](LICENSE), like the rest of Grace.
