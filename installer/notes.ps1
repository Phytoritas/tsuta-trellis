# Writes the text of a release, the part of CHANGELOG.md about the current version and how to get the files.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = [regex]::Match((Get-Content -Raw (Join-Path $root 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
$changes = Get-Content -Raw (Join-Path $root 'CHANGELOG.md')
$part = [regex]::Match($changes, "(?ms)^## $([regex]::Escape($version))\s*(.*?)\s*(?=^## |\z)").Groups[1].Value
if (-not $part) { throw "CHANGELOG.md says nothing about version $version." }

@"
$part

### Download

| File | |
| --- | --- |
| **Tsuta-Trellis-Setup.exe** | Installs for your account, with a Start menu entry and an uninstaller. |
| **Tsuta-Trellis-Portable.zip** | Unpack it anywhere and run it. |

For Windows 11, 64-bit. The program isn't code signed yet, so Windows may show a warning at the first start. Choose **More info**, then **Run anyway**.

SHA256SUMS.txt holds the checksums. The [GitHub CLI](https://cli.github.com) can confirm that a file was built from this repository.

~~~
gh attestation verify Tsuta-Trellis-Setup.exe --repo Phytoritas/tsuta-trellis
~~~
"@
