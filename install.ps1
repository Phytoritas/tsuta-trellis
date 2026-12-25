# Build both programs, then use the same per-user installer as a release.
# -Built reuses both executables in target\release.
param([switch] $Built)

$ErrorActionPreference = 'Stop'
if ($env:TSUTA_HOME -or $env:TRELLIS_HOME -or $env:TRELLIS_TEST_PIPE) {
    throw 'Install from a new terminal outside the trial environment.'
}
if (!$Built) {
    cargo build --release --locked -p tsuta-win -p tsuta-trellis --target-dir (Join-Path $PSScriptRoot 'target') --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
}

& (Join-Path $PSScriptRoot 'installer\pack.ps1')
$setup = Join-Path $PSScriptRoot 'dist\Tsuta-Win-Setup.exe'
$process = Start-Process -FilePath $setup -PassThru
# The installer may start either program. Only wait for the installer itself.
$process.WaitForExit()
if ($process.ExitCode -ne 0) { throw "Setup ended with code $($process.ExitCode)." }
