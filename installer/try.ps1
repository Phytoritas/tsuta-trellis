<#
Tries the installer in the folder dist on a PC without Tsuta Trellis, as every release does before it is published.
It installs the program, starts it, updates it while it runs and uninstalls it again.
#>
$ErrorActionPreference = 'Stop'

$setup = Join-Path (Split-Path $PSScriptRoot) 'dist\Tsuta-Trellis-Setup.exe'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Tsuta Trellis'
$program = Join-Path $folder 'tsuta-trellis.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Tsuta Trellis.lnk'
$settings = Join-Path $env:APPDATA 'Tsuta Trellis\settings.json'
$paths = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\tsuta-trellis.exe'
$entries = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'

if (Test-Path -LiteralPath $folder) { throw 'Tsuta Trellis is installed on this PC, and this script would remove it.' }

function Start-Quietly([string] $file) {
    # -Wait would also wait for the Trellis that the installer starts.
    $process = Start-Process -FilePath $file -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -PassThru
    if (-not $process.WaitForExit(120000)) { throw "$file does not end." }
    if ($process.ExitCode -ne 0) { throw "$file ended with $($process.ExitCode)." }
}

function Wait-Until([string] $what, [scriptblock] $test) {
    foreach ($turn in 1..150) {
        if (& $test) { return Write-Output "Checked: $what" }
        Start-Sleep -Milliseconds 200
    }
    throw "Failed: $what"
}

function Get-Trellis { Get-Process -Name 'tsuta-trellis' -ErrorAction Ignore }
function Get-Entry { Get-ItemProperty -Path $entries | Where-Object DisplayName -eq 'Tsuta Trellis' }

Start-Quietly $setup
Wait-Until 'The program and its shortcut are there.' { (Test-Path -LiteralPath $program) -and (Test-Path -LiteralPath $shortcut) }
Wait-Until 'Windows lists the version.' { (Get-Entry).DisplayVersion -eq (Get-Item -LiteralPath $program).VersionInfo.ProductVersion }

$first = Start-Process -FilePath $program -ArgumentList '--tray' -PassThru
Wait-Until 'The program runs and Windows finds it by name.' { (Test-Path -LiteralPath $paths) -and (Get-ItemProperty -LiteralPath $paths).'(default)' -eq $program }

Start-Process -FilePath $program -ArgumentList $env:SystemRoot -Wait
Start-Quietly $setup
Wait-Until 'An update ends the program and starts it again.' { $first.HasExited -and (Get-Trellis) }

# At its end the program writes down which tabs are open.
Start-Process -FilePath $program -ArgumentList '--quit' -Wait
Wait-Until 'The tabs from before the update are open again.' { (Get-Content -Raw -LiteralPath $settings | ConvertFrom-Json).tabs.upper.folder -contains $env:SystemRoot }

Start-Quietly (Join-Path $folder 'unins000.exe')
Wait-Until 'Nothing of the program is left.' {
    -not (Get-Trellis) -and -not (Get-Entry) -and -not (@($folder, $shortcut, $paths) | Where-Object { Test-Path -LiteralPath $_ })
}
