# Emulator smoke test (BLUEPRINT M0.6, M2.12, M3.9). Windows / PowerShell 5.1+.
#
# Builds the panel, the APK and the agent, boots an API 24 emulator whose WebView is replaced by WebView 83
# (the oldest WebView the panel supports, see docs/spikes/m0.6-webview.md), installs the app and checks that the
# panel renders live demo data (clock and CPU) from the agent. Measures cold start. Exit code 0 only if everything
# passed. The emulator and the agent are always stopped at the end.
#
#   pwsh tools/emu/smoke.ps1 [-SkipBuild] [-Window] [-Runs 5] [-OutDir docs/spikes/img]
#
# The emulator gets its own console port, so a physical phone on USB is never used by this script.
# Caveat: the agent's USB loop watches every adb device and will also link a real phone that has the app.
param(
    [switch]$SkipBuild,
    [switch]$Window,
    [string]$Avd = 'rd_api24',
    [int]$Runs = 5,
    [int]$Port = 5580,
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'docs\spikes\img' }
New-Item -ItemType Directory -Force $OutDir | Out-Null

if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
if (-not $env:JAVA_HOME -and (Test-Path 'C:\Users\atech\tools\jdk17')) { $env:JAVA_HOME = 'C:\Users\atech\tools\jdk17' }
$emulatorExe = Join-Path $env:ANDROID_HOME 'emulator\emulator.exe'
$adbExe = Join-Path $env:ANDROID_HOME 'platform-tools\adb.exe'
$buildTools = (Get-ChildItem (Join-Path $env:ANDROID_HOME 'build-tools') | Sort-Object Name | Select-Object -Last 1).FullName
$serial = "emulator-$Port"
$env:ANDROID_SERIAL = $serial
$work = Join-Path $env:TEMP ("rd-smoke-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$wvDir = Join-Path $root 'target-emu\webview'
$agentProc = $null
$emuProc = $null

function Step($m) { Write-Host "[smoke] $m" }
function Adb { & $adbExe @args }
function Fail($m) { throw "SMOKE FAILED: $m" }

function Wait-Boot([int]$seconds = 300) {
    Adb wait-for-device | Out-Null
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt $seconds) {
        $b = (Adb shell getprop sys.boot_completed 2>$null | Out-String).Trim()
        if ($b -eq '1') { return }
        Start-Sleep 3
    }
    Fail "emulator did not boot in $seconds s"
}

# AOSP WebView 83 (android11-release prebuilt) repackaged as com.android.chrome, the one WebView provider an API 24
# image lets us replace. Cached under target-emu/webview.
function Ensure-WebViewApk {
    $out = Join-Path $wvDir 'wv-chrome.apk'
    if (Test-Path $out) { return $out }
    New-Item -ItemType Directory -Force $wvDir | Out-Null
    $b64 = Join-Path $wvDir 'webview.apk.b64'
    $src = Join-Path $wvDir 'webview-android11-release-x86.apk'
    if (-not (Test-Path $src)) {
        Step 'downloading AOSP WebView 83 (44 MB)'
        $url = 'https://android.googlesource.com/platform/external/chromium-webview/+/refs/heads/android11-release/prebuilt/x86/webview.apk?format=TEXT'
        & curl.exe -sSL --fail -o $b64 $url
        if ($LASTEXITCODE -ne 0) { Fail 'download of the WebView APK failed' }
        [IO.File]::WriteAllBytes($src, [Convert]::FromBase64String(([IO.File]::ReadAllText($b64)).Trim()))
        Remove-Item $b64
    }
    $unsigned = Join-Path $wvDir 'wv-unsigned.apk'
    $aligned = Join-Path $wvDir 'wv-aligned.apk'
    & python (Join-Path $PSScriptRoot 'patch-webview.py') $src $unsigned
    if ($LASTEXITCODE -ne 0) { Fail 'patch-webview.py failed' }
    & (Join-Path $buildTools 'zipalign.exe') -f -p 4 $unsigned $aligned
    if ($LASTEXITCODE -ne 0) { Fail 'zipalign failed' }
    $ks = Join-Path $env:USERPROFILE '.android\debug.keystore'
    if (-not (Test-Path $ks)) { Fail "missing $ks (build the Android app once to create it)" }
    & (Join-Path $buildTools 'apksigner.bat') sign --ks $ks --ks-pass pass:android --out $out $aligned
    if ($LASTEXITCODE -ne 0) { Fail 'apksigner failed' }
    return $out
}

function Stop-All {
    Step 'cleanup'
    try { if ($emuProc -and -not $emuProc.HasExited) { & $adbExe -s $serial emu kill 2>$null | Out-Null; Start-Sleep 4 } } catch { }
    foreach ($n in 'qemu-system-i386', 'qemu-system-x86_64') {
        # Only the instance we started: its command line carries our console port.
        Get-CimInstance Win32_Process -Filter "Name='$n.exe'" -ErrorAction SilentlyContinue |
            Where-Object { $_.CommandLine -match "-port $Port" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    }
    try { if ($emuProc -and -not $emuProc.HasExited) { Stop-Process -Id $emuProc.Id -Force } } catch { }
    try { if ($agentProc -and -not $agentProc.HasExited) { Stop-Process -Id $agentProc.Id -Force } } catch { }
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

$result = 0
try {
    New-Item -ItemType Directory -Force $work | Out-Null
    foreach ($p in $emulatorExe, $adbExe) { if (-not (Test-Path $p)) { Fail "missing $p" } }
    if (-not (& $emulatorExe -list-avds | Select-String -SimpleMatch $Avd)) {
        Fail "AVD $Avd not found. Create: sdkmanager 'system-images;android-24;google_apis;x86'; avdmanager create avd -n $Avd -k 'system-images;android-24;google_apis;x86' -d pixel"
    }
    if ((Test-NetConnection 127.0.0.1 -Port 47600 -WarningAction SilentlyContinue).TcpTestSucceeded) { Fail 'port 47600 is already in use (another agent running?)' }

    if (-not $SkipBuild) {
        Step 'build panel'
        Push-Location (Join-Path $root 'web'); try { & pnpm --filter panel build | Out-Null; if ($LASTEXITCODE) { Fail 'panel build' } } finally { Pop-Location }
        Step 'build APK'
        Push-Location (Join-Path $root 'android'); try { & .\gradlew.bat assembleDebug -q; if ($LASTEXITCODE) { Fail 'assembleDebug' } } finally { Pop-Location }
        Step 'build agent'
        $env:CARGO_TARGET_DIR = Join-Path $root 'target-emu'
        Push-Location $root; try { & cargo build -p rustydeck-agent -q; if ($LASTEXITCODE) { Fail 'cargo build' } } finally { Pop-Location }
    }
    $apk = Join-Path $root 'android\app\build\outputs\apk\debug\app-debug.apk'
    $agentExe = Join-Path $root 'target-emu\debug\rustydeck-agent.exe'
    foreach ($p in $apk, $agentExe, (Join-Path $root 'web\apps\panel\dist\index.html')) { if (-not (Test-Path $p)) { Fail "missing $p (run without -SkipBuild)" } }
    $wvApk = Ensure-WebViewApk

    Step 'start agent (demo)'
    $agentProc = Start-Process $agentExe -PassThru -WindowStyle Hidden -RedirectStandardError (Join-Path $work 'agent.err') -RedirectStandardOutput (Join-Path $work 'agent.out') `
        -ArgumentList '--demo', '--no-tray', '--config', (Join-Path $work 'cfg'), '--panel-dir', (Join-Path $root 'web\apps\panel\dist')
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Test-NetConnection 127.0.0.1 -Port 47600 -WarningAction SilentlyContinue).TcpTestSucceeded) {
        if ($agentProc.HasExited -or $sw.Elapsed.TotalSeconds -gt 30) { Fail 'agent did not start' }
        Start-Sleep 1
    }

    Step "boot emulator $Avd on $serial"
    $emuArgs = @('-avd', $Avd, '-port', $Port, '-no-snapshot', '-no-audio', '-no-boot-anim', '-gpu', 'swiftshader_indirect', '-writable-system')
    if (-not $Window) { $emuArgs += '-no-window' }
    $emuProc = Start-Process $emulatorExe -ArgumentList $emuArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $work 'emu.out') -RedirectStandardError (Join-Path $work 'emu.err')
    Start-Sleep 15
    Wait-Boot
    $sdk = (Adb shell getprop ro.build.version.sdk | Out-String).Trim()
    if ($sdk -ne '24') { Fail "expected API 24, got '$sdk'" }

    $ver = (Adb shell dumpsys package com.android.chrome | Select-String 'versionName=(\S+)' | Select-Object -First 1).Matches.Groups[1].Value
    if (-not $ver.StartsWith('83.')) {
        Step "WebView provider is $ver; installing WebView 83 into /system (emulator only)"
        Adb root | Out-Null; Start-Sleep 3
        if ((Adb remount 2>&1 | Out-String) -notmatch 'succeeded') { Fail 'adb remount failed' }
        Adb push $wvApk /system/app/Chrome/Chrome.apk | Out-Null
        Adb reboot; Start-Sleep 25
        Wait-Boot
        $ver = (Adb shell dumpsys package com.android.chrome | Select-String 'versionName=(\S+)' | Select-Object -First 1).Matches.Groups[1].Value
        if (-not $ver.StartsWith('83.')) { Fail "WebView is still $ver after the swap" }
    }
    Step "API $sdk, WebView $ver"

    Step 'install app'
    if ((Adb install -r $apk | Out-String) -notmatch 'Success') { Fail 'adb install' }
    # The agent links the phone (pushes the pin, sets up adb reverse) on its own; wait for the rule.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not ((Adb reverse --list | Out-String) -match 'tcp:47600')) {
        if ($sw.Elapsed.TotalSeconds -gt 90) { Fail 'agent never linked the emulator (no adb reverse rule)' }
        Start-Sleep 2
    }

    Step "cold start x$Runs"
    $times = @()
    for ($i = 0; $i -lt $Runs; $i++) {
        Adb shell am force-stop com.projectfuel.rustydeck | Out-Null
        Start-Sleep 2
        $o = Adb shell am start -W -n com.projectfuel.rustydeck/.MainActivity | Out-String
        if ($o -notmatch 'TotalTime:\s*(\d+)') { Fail "am start gave no TotalTime: $o" }
        $times += [int]$Matches[1]
        Start-Sleep 3
    }
    $sorted = $times | Sort-Object
    $median = $sorted[[int][math]::Floor($sorted.Count / 2)]
    Step ("TotalTime ms: {0}  median {1}" -f ($times -join ','), $median)

    Step 'check that the panel shows live data'
    Adb shell am force-stop com.projectfuel.rustydeck | Out-Null
    Adb logcat -c
    Adb shell am start -n com.projectfuel.rustydeck/.MainActivity | Out-Null
    $ok = $false; $xml = ''
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt 40) {
        Start-Sleep 2
        Adb shell uiautomator dump /sdcard/rd-ui.xml 2>&1 | Out-Null
        $xml = (Adb shell cat /sdcard/rd-ui.xml | Out-String)
        if ($xml -match 'text="CPU"' -and $xml -match 'text="\d{1,2}:\d{2}') { $ok = $true; break }
    }
    Adb shell screencap -p /sdcard/rd-smoke.png | Out-Null
    Adb pull /sdcard/rd-smoke.png (Join-Path $OutDir 'smoke-latest.png') | Out-Null
    $log = Adb logcat -d | Out-String
    if ($log -match 'SyntaxError|FATAL EXCEPTION') { Fail ("page error in logcat: " + (($log -split "`n" | Select-String 'SyntaxError|FATAL EXCEPTION' | Select-Object -First 2) -join ' | ')) }
    if (-not $ok) { Fail 'panel did not show the clock and the CPU widget within 40 s (see smoke-latest.png)' }
    Step "time to live data (incl. uiautomator overhead): ~$([int]$sw.Elapsed.TotalSeconds) s"

    $apkSize = (Get-Item $apk).Length
    Write-Host ("RESULT: PASS api=$sdk webview=$ver cold_start_median_ms=$median runs=" + ($times -join ',') + " debug_apk_bytes=$apkSize")
}
catch {
    Write-Host $_ -ForegroundColor Red
    if ($work -and (Test-Path (Join-Path $work 'agent.err'))) { Write-Host '--- agent log tail'; Get-Content (Join-Path $work 'agent.err') -Tail 15 }
    $result = 1
}
finally { Stop-All }
exit $result
