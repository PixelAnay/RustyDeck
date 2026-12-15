<#
.SYNOPSIS
  Builds a local RustyDeck release package for Windows x64. Publishes nothing.
.DESCRIPTION
  Panel and editor, the agent (release mode), the Android DEBUG-signed APK, then
  dist/rustydeck-<version>-windows-x64/, a .zip and SHA256SUMS.txt.
  Safe to run again: the dist folder for this version is rebuilt from scratch.
.PARAMETER Fast
  Build the agent with the `fast` profile (no LTO, parallel codegen, incremental). Several times quicker, slightly bigger and slower binary. For local installs only; published builds never use it.
.PARAMETER SkipAndroid
  Skip the APK (the package then has no rustydeck.apk).
#>
[CmdletBinding()]
param([switch]$SkipAndroid, [switch]$Fast)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

# Run a program with an argument array (no shell string) and stop on a non-zero exit code.
function Invoke-Step {
    param([string]$Name, [string]$Exe, [string[]]$Arguments, [string]$WorkDir = $root)
    Write-Host "==> $Name" -ForegroundColor Cyan
    Push-Location $WorkDir
    # Windows PowerShell 5.1 turns native stderr (cargo progress) into errors; judge by exit code only.
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $Exe @Arguments 2>&1 | ForEach-Object { "$_" } | Write-Host
        if ($LASTEXITCODE -ne 0) { throw "$Name failed with exit code $LASTEXITCODE" }
    } finally { $ErrorActionPreference = $prev; Pop-Location }
}

function Format-Size([long]$Bytes) { '{0:N2} MB' -f ($Bytes / 1MB) }

# Version from the workspace Cargo.toml ([workspace.package] version).
$cargoToml = Get-Content -Raw (Join-Path $root 'Cargo.toml')
if ($cargoToml -notmatch '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"(\d+\.\d+\.\d+[0-9A-Za-z.+-]*)"') {
    throw 'Could not read the version from [workspace.package] in Cargo.toml'
}
$version = $Matches[1]
$name = "rustydeck-$version-windows-x64"
Write-Host "RustyDeck $version" -ForegroundColor Green

# Web apps.
Invoke-Step 'pnpm install' 'pnpm' @('--dir', 'web', 'install', '--frozen-lockfile')
Invoke-Step 'pnpm build' 'pnpm' @('--dir', 'web', '-r', 'build')
$panelDist = Join-Path $root 'web\apps\panel\dist'
$editorDist = Join-Path $root 'web\apps\editor\dist'
foreach ($d in @($panelDist, $editorDist)) {
    if (-not (Test-Path (Join-Path $d 'index.html'))) { throw "Missing build output: $d\index.html" }
}

# Agent.
$profileName = if ($Fast) { 'fast' } else { 'release' }
Invoke-Step "cargo build --profile $profileName" 'cargo' @('build', '--profile', $profileName, '-p', 'rustydeck-agent')
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$agentExe = Join-Path $targetDir "$profileName\rustydeck-agent.exe"
if (-not (Test-Path $agentExe)) { throw "Missing $agentExe" }

# Android (debug build; the release build needs a keystore that does not exist yet).
$apk = $null
if (-not $SkipAndroid) {
    if (-not $env:JAVA_HOME -and (Test-Path 'C:\Users\atech\tools\jdk17')) { $env:JAVA_HOME = 'C:\Users\atech\tools\jdk17' }
    if (-not $env:ANDROID_HOME -and $env:LOCALAPPDATA -and (Test-Path (Join-Path $env:LOCALAPPDATA 'Android\Sdk'))) {
        $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
    }
    if (-not $env:JAVA_HOME) { throw 'JAVA_HOME is not set and no JDK 17 was found' }
    if (-not $env:ANDROID_HOME) { throw 'ANDROID_HOME is not set and no Android SDK was found' }
    Invoke-Step 'gradlew assembleDebug' (Join-Path $root 'android\gradlew.bat') @('assembleDebug') (Join-Path $root 'android')
    $apk = Join-Path $root 'android\app\build\outputs\apk\debug\app-debug.apk'
    if (-not (Test-Path $apk)) { throw "Missing $apk" }
    Write-Warning 'The APK is DEBUG-SIGNED. It is for 0.1.0 testing only. A release keystore does not exist yet (BLUEPRINT M4.13, M11.1).'
}

# Assemble.
$dist = Join-Path $root 'dist'
$pkg = Join-Path $dist $name
$zip = Join-Path $dist "$name.zip"
$sums = Join-Path $dist 'SHA256SUMS.txt'
$distFull = [IO.Path]::GetFullPath($dist)
$updateExePath = Join-Path $dist 'rustydeck-agent-windows-x64.exe'
foreach ($p in @($pkg, $zip, $sums, $updateExePath)) {
    if (-not ([IO.Path]::GetFullPath($p)).StartsWith($distFull + [IO.Path]::DirectorySeparatorChar)) { throw "Refusing to delete outside dist: $p" }
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
}
New-Item -ItemType Directory -Force -Path $pkg | Out-Null
Copy-Item $agentExe (Join-Path $pkg 'rustydeck-agent.exe')
Copy-Item -Recurse $panelDist (Join-Path $pkg 'panel')
Copy-Item -Recurse $editorDist (Join-Path $pkg 'editor')
if ($apk) { Copy-Item $apk (Join-Path $pkg 'rustydeck.apk') }
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $pkg 'LICENSE')
# The bare agent exe is the self-update asset (docs/RELEASING.md, rd-update). Same bytes as in the zip.
$updateExe = Join-Path $dist 'rustydeck-agent-windows-x64.exe'
Copy-Item $agentExe $updateExe

$apkLine = if ($apk) { 'rustydeck.apk   the phone app (DEBUG-SIGNED test build, see below)' } else { '(no phone app in this package)' }
$readme = @"
RustyDeck $version (Windows x64)

Quick start
1. Double-click rustydeck-agent.exe. Windows may show a SmartScreen warning because
   the file is not signed yet. Choose "More info", then "Run anyway".
2. Look for the RustyDeck icon in the system tray (it may be under the ^ arrow).
3. Right-click the icon and choose "Open editor". Your browser opens the editor on
   this PC only (127.0.0.1). Add --demo to the command line to try fake data first.
4. Right-click the icon and choose "Open panel" to see the panel in the browser.

Phone over USB
1. On the phone: Settings > About phone, tap "Build number" 7 times, then open
   Developer options and turn on "USB debugging".
2. Install rustydeck.apk on the phone (for example: adb install rustydeck.apk).
   This is a debug-signed test build. Android may ask to allow installs from unknown sources.
3. Plug the phone into the PC and accept the "Allow USB debugging" prompt.
4. Keep rustydeck-agent.exe running, then open the RustyDeck app on the phone.
   The agent runs adb reverse for you. adb must be installed (Android platform-tools).

Files
rustydeck-agent.exe   the agent
panel\                the panel web app (served by the agent)
editor\               the editor web app (served by the agent)
$apkLine
LICENSE               MIT

Keep panel\ and editor\ next to the exe. Settings are stored in your user config folder.
RustyDeck has no telemetry and no accounts. More: https://github.com/PixelAnay/RustyDeck
"@
Set-Content -Path (Join-Path $pkg 'README.txt') -Value $readme -Encoding UTF8

Compress-Archive -Path $pkg -DestinationPath $zip -CompressionLevel Optimal

$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
$lines = @("$hash  $name.zip")
$exeHash = (Get-FileHash -Algorithm SHA256 $updateExe).Hash.ToLowerInvariant()
$lines += "$exeHash  rustydeck-agent-windows-x64.exe"
if ($apk) {
    $apkHash = (Get-FileHash -Algorithm SHA256 (Join-Path $pkg 'rustydeck.apk')).Hash.ToLowerInvariant()
    $lines += "$apkHash  rustydeck.apk"
}
Set-Content -Path $sums -Value $lines -Encoding ASCII

Write-Host ''
Write-Host 'Sizes' -ForegroundColor Green
Get-ChildItem $pkg -File | ForEach-Object { '  {0,-24} {1}' -f $_.Name, (Format-Size $_.Length) }
foreach ($sub in 'panel', 'editor') {
    $bytes = (Get-ChildItem (Join-Path $pkg $sub) -Recurse -File | Measure-Object Length -Sum).Sum
    '  {0,-24} {1}' -f "$sub\", (Format-Size $bytes)
}
'  {0,-24} {1}' -f "$name.zip", (Format-Size (Get-Item $zip).Length)
Write-Host "Package: $pkg"
Write-Host "Zip:     $zip"
Write-Host "Sums:    $sums"
