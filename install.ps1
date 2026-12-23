<#
Builds Tsuta Trellis and puts it where it stays, together with an entry in the start menu. A Trellis that runs is
asked to end first, and the new one waits beside the clock.

-Built takes the program that was built last.
#>
param([switch] $Built)

$ErrorActionPreference = 'Stop'
$fresh = Join-Path $PSScriptRoot 'target\release\tsuta-trellis.exe'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Tsuta Trellis'
$program = Join-Path $folder 'tsuta-trellis.exe'

if (-not $Built) {
    cargo build --release -p tsuta-trellis --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
}

$ran = [bool] (Get-Process -Name 'tsuta-trellis' -ErrorAction SilentlyContinue)
$ending = Start-Process -FilePath $fresh -ArgumentList '--quit' -Wait -PassThru
if ($ending.ExitCode -ne 0) { throw 'Tsuta Trellis is still at work. Please run this again when it is done.' }

[void] (New-Item -ItemType Directory -Path $folder -Force)
# Windows may need the file of the former program for a few more seconds, so it only gets another name.
Get-ChildItem -LiteralPath $folder -Filter '*.old' | Remove-Item -ErrorAction SilentlyContinue
if (Test-Path -LiteralPath $program) {
    Rename-Item -LiteralPath $program -NewName ('{0:yyyyMMdd-HHmmss}.old' -f (Get-Date))
}
Copy-Item -LiteralPath $fresh -Destination $program

$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Tsuta Trellis.lnk'))
$shortcut.TargetPath = $program
$shortcut.Save()

# Started by Windows itself, so it neither ends together with this terminal nor takes over its variables.
$line = "`"$program`" --tray" + $(if ($ran) { ' --last-tabs' })
$start = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $line }
if ($start.ReturnValue -ne 0) { throw "Windows did not start $program ($($start.ReturnValue))." }
Write-Output $program
