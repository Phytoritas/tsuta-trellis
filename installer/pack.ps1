<#
Packs the program that was built last. The folder dist then holds the installer, the portable archive and the
checksums of both. The compiler for the installer is downloaded once, compared with its known checksum and kept in target.
#>
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$root = Split-Path $PSScriptRoot
$program = Join-Path $root 'target\release\tsuta-trellis.exe'
$dist = Join-Path $root 'dist'
$version = (Get-Item -LiteralPath $program).VersionInfo.ProductVersion

$inno = '7.1.1'
$known = '116CC1548C861F2F9BB9AEF9B3017ED834E49804B6435853A8B6BA2E8F76BA67'
$tool = Join-Path $root "target\inno-setup-$inno"
if (-not (Test-Path -LiteralPath $tool)) {
    $archive = "$tool.zip"
    Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/tools.innosetup/$inno/tools.innosetup.$inno.nupkg" -OutFile $archive
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $known) { throw "The download of Inno Setup $inno is not the expected one." }
    Expand-Archive -LiteralPath $archive -DestinationPath $tool
}

if (Test-Path -LiteralPath $dist) { Get-ChildItem -LiteralPath $dist -File | Remove-Item }
[void] (New-Item -ItemType Directory -Path $dist -Force)

& "$tool\tools\ISCC.exe" /Qp "/DVersion=$version" (Join-Path $PSScriptRoot 'tsuta-trellis.iss')
if ($LASTEXITCODE -ne 0) { throw 'The installer was not built.' }

$portable = Join-Path $root 'target\portable\Tsuta Trellis'
[void] (New-Item -ItemType Directory -Path $portable -Force)
Copy-Item -LiteralPath $program -Destination $portable
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $portable 'LICENSE.txt')
Copy-Item -LiteralPath (Join-Path $root 'THIRD-PARTY-LICENSES.md') -Destination $portable
Compress-Archive -LiteralPath $portable -DestinationPath (Join-Path $dist 'Tsuta-Trellis-Portable.zip') -CompressionLevel Optimal

$sums = Get-ChildItem -LiteralPath $dist -File | Sort-Object Name | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $_.Name
}
Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Value $sums -Encoding ascii

Get-ChildItem -LiteralPath $dist | Select-Object Name, Length
