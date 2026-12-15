<#
.SYNOPSIS
  Rebuilds RustyDeck from this checkout and installs it for the current user. For the owner's own PC.
.DESCRIPTION
  1. package.ps1 builds the release package (agent, panel, editor, APK unless -SkipAndroid).
  2. Stops rustydeck-agent.exe if it runs from the install folder.
  3. Copies the package contents to %LOCALAPPDATA%\Programs\RustyDeck.
  4. Starts the agent again (unless -NoStart).
  Settings in %APPDATA%\RustyDeck are never touched. Nothing is published.
.PARAMETER Release
  Build the agent with the full release profile (LTO, slow). Default is the quick 'fast' profile.
.PARAMETER SkipAndroid
  Passed to package.ps1.
.PARAMETER NoStart
  Do not start the agent afterwards.
.PARAMETER SkipBuild
  Reuse the package already in dist/ (fast re-install).
#>
[CmdletBinding()]
param([switch]$SkipAndroid, [switch]$NoStart, [switch]$SkipBuild, [switch]$Release)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\RustyDeck'

if (-not $SkipBuild) {
    $pkgArgs = @{}
if ($SkipAndroid) { $pkgArgs['SkipAndroid'] = $true }
if (-not $Release) { $pkgArgs['Fast'] = $true }
& (Join-Path $PSScriptRoot 'package.ps1') @pkgArgs
}

$cargoToml = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($cargoToml -notmatch '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"') { throw 'Could not read the version from Cargo.toml' }
$pkg = Join-Path $root "dist\rustydeck-$($Matches[1])-windows-x64"
if (-not (Test-Path (Join-Path $pkg 'rustydeck-agent.exe'))) { throw "No package at $pkg. Run without -SkipBuild." }

# Stop only the agent that runs from the install folder, so a dev or test agent elsewhere is left alone.
$target = [IO.Path]::GetFullPath((Join-Path $installDir 'rustydeck-agent.exe'))
$running = Get-Process -Name 'rustydeck-agent' -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -and ([IO.Path]::GetFullPath($_.Path) -ieq $target) } catch { $false }
}
foreach ($p in $running) {
    Write-Host "Stopping agent (pid $($p.Id))"
    $null = $p.CloseMainWindow()
    if (-not $p.WaitForExit(3000)) { Stop-Process -Id $p.Id -Force; $p.WaitForExit(5000) | Out-Null }
}

New-Item -ItemType Directory -Force -Path $installDir | Out-Null
# Replace the program files; panel/ and editor/ are replaced whole so no stale files stay behind.
foreach ($sub in 'panel', 'editor') {
    $d = Join-Path $installDir $sub
    if (Test-Path $d) { Remove-Item -Recurse -Force $d }
}
# A leftover .old exe from a self-update swap is not needed any more.
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $installDir 'rustydeck-agent.exe.old')
Copy-Item -Recurse -Force (Join-Path $pkg '*') $installDir
Write-Host "Installed to $installDir"

if (-not $NoStart) {
    Start-Process -FilePath $target -WorkingDirectory $installDir
    Write-Host 'Agent started.'
}
