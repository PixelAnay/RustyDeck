<#
.SYNOPSIS
  Builds the per-user Windows installer with Inno Setup from dist/. Publishes nothing.
.DESCRIPTION
  Needs the package from package.ps1 and Inno Setup 6 (iscc.exe on PATH, or installed in Program Files).
  Output: dist/rustydeck-<version>-setup.exe. The installer is NOT code-signed (docs/SIGNING.md).
#>
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$cargoToml = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($cargoToml -notmatch '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"') { throw 'Could not read the version from Cargo.toml' }
$version = $Matches[1]
$src = Join-Path $root "dist\rustydeck-$version-windows-x64"
if (-not (Test-Path (Join-Path $src 'rustydeck-agent.exe'))) { throw "No package at $src. Run tools\release\package.ps1 first." }

$iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    $iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
        Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup 6 was not found. Install it (https://jrsoftware.org/isinfo.php) and run again.' }
& $iscc "/DAppVersion=$version" "/DSourceDir=$src" (Join-Path $PSScriptRoot 'rustydeck.iss')
if ($LASTEXITCODE -ne 0) { throw "iscc failed with exit code $LASTEXITCODE" }
Write-Host "Installer: $(Join-Path $root "dist\rustydeck-$version-setup.exe")"
