# Fails when an .exe needs a DLL that is not part of Windows (Microsoft's C runtime).
# The names of the DLLs are plain text in the file, so no other tool is needed.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path $Exe)))
if ($text -notmatch '(?i)kernel32\.dll') { throw "$Exe names no Windows DLL at all: is it a program?" }
$bad = [regex]::Matches($text, '(?i)(vcruntime|msvcp|api-ms-win-crt-)[\w-]*\.dll') | ForEach-Object Value | Sort-Object -Unique
if ($bad) { throw "$Exe needs: $($bad -join ', '). See .cargo/config.toml." }
"$Exe needs only Windows' own DLLs."
