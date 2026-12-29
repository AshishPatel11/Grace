# Fails when an .exe needs a DLL that is not part of Windows (Microsoft's C runtime).
# The names of the DLLs are plain text in the file, so no other tool is needed.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$latin = [Text.Encoding]::GetEncoding(28591)
$text = $latin.GetString([IO.File]::ReadAllBytes((Resolve-Path $Exe)))
# Microsoft's console is inside as two whole files (src/console.rs). They use the C runtime that is a part of
# Windows 10 and 11, so they are taken out of the text first. Grace itself must not need any.
foreach ($name in 'conpty.dll', 'OpenConsole.exe') {
    $own = $latin.GetString([IO.File]::ReadAllBytes((Join-Path $PSScriptRoot "../vendor/conpty/$name")))
    if (-not $text.Contains($own)) { throw "$name is not inside $Exe as it is." }
    $text = $text.Replace($own, '')
}
if ($text -notmatch '(?i)kernel32\.dll') { throw "$Exe names no Windows DLL at all: is it a program?" }
$bad = [regex]::Matches($text, '(?i)(vcruntime|msvcp|api-ms-win-crt-)[\w-]*\.dll') | ForEach-Object Value | Sort-Object -Unique
if ($bad) { throw "$Exe needs: $($bad -join ', '). See .cargo/config.toml." }
"$Exe needs only Windows' own DLLs."
