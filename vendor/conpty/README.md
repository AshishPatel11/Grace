# Microsoft's console host

`conpty.dll` and `OpenConsole.exe`, version 1.25.2612.18001, for 64-bit PCs. They are a part of
[Windows Terminal](https://github.com/microsoft/terminal), made and signed by Microsoft, with the MIT
licence (`LICENSE` in this folder). Microsoft gives them to other programs as the package
[Microsoft.Windows.Console.ConPTY](https://www.nuget.org/packages/Microsoft.Windows.Console.ConPTY). These are from
its version 1.25.261218001 (SHA-256 of the package:
`86e2d70f26646b6d717471d31d3c66651de9c2d96fd3e893a798e1682c9054ed`).

They go into `grace.exe` as they are. Why, and how they are unpacked: `src/console.rs`.

| File | SHA-256 |
|---|---|
| `conpty.dll` | `0942fb3251d93a0da10fdb14a67addd841ed884fa2e3198edebcf11a226d6a12` |
| `OpenConsole.exe` | `df8593637a0609b291633c5652bdf887b3d7375c2e68194f56a6593525744980` |

**A new version:** take both files of the same package (`x64`), look at the signature
(`Get-AuthenticodeSignature`: valid, Microsoft Corporation), change `VERSION` in `src/console.rs` and this page,
and run `python tests/window/run_all.py`.
