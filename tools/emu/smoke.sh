#!/usr/bin/env bash
# Emulator smoke test for CI (Linux). Same checks as smoke.ps1, but the emulator is already running (started by
# reactivecircus/android-emulator-runner with -writable-system) and the panel, APK and agent are already built:
#   web/apps/panel/dist, android/app/build/outputs/apk/debug/app-debug.apk, target-emu/debug/rustydeck-agent
# Exit code 0 only if the panel shows the clock and the CPU widget with live demo data on API 24 + WebView 83.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT="${SMOKE_OUT:-$ROOT/target-emu/smoke}"
WV="$ROOT/target-emu/webview"
RUNS="${SMOKE_RUNS:-5}"
APK="$ROOT/android/app/build/outputs/apk/debug/app-debug.apk"
AGENT="$ROOT/target-emu/debug/rustydeck-agent"
PKG=com.projectfuel.rustydeck
WORK="$(mktemp -d)"
mkdir -p "$OUT" "$WV"
AGENT_PID=""

log() { echo "[smoke] $*"; }
fail() { echo "SMOKE FAILED: $*" >&2; exit 1; }
cleanup() {
  log cleanup
  [ -n "$AGENT_PID" ] && kill "$AGENT_PID" 2>/dev/null || true
  adb emu kill >/dev/null 2>&1 || true
  [ -f "$WORK/agent.err" ] && { echo "--- agent log tail"; tail -n 15 "$WORK/agent.err"; } || true
  rm -rf "$WORK"
}
trap cleanup EXIT

wait_boot() {
  adb wait-for-device
  for _ in $(seq 1 100); do
    [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" = "1" ] && return 0
    sleep 3
  done
  fail "emulator did not boot"
}
webview_version() { adb shell dumpsys package com.android.chrome | tr -d '\r' | sed -n 's/.*versionName=\([^ ]*\).*/\1/p' | head -n1; }

for f in "$APK" "$AGENT" "$ROOT/web/apps/panel/dist/index.html"; do [ -f "$f" ] || fail "missing $f"; done

# WebView 83: AOSP android11-release prebuilt, repackaged as com.android.chrome (see docs/spikes/m0.6-webview.md).
BT="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -n1)"
if [ ! -f "$WV/wv-chrome.apk" ]; then
  if [ ! -f "$WV/webview-android11-release-x86.apk" ]; then
    log "download WebView 83"
    curl -sSL --fail "https://android.googlesource.com/platform/external/chromium-webview/+/refs/heads/android11-release/prebuilt/x86/webview.apk?format=TEXT" | base64 -d > "$WV/webview-android11-release-x86.apk"
  fi
  python3 "$ROOT/tools/emu/patch-webview.py" "$WV/webview-android11-release-x86.apk" "$WV/wv-unsigned.apk"
  "$BT/zipalign" -f -p 4 "$WV/wv-unsigned.apk" "$WV/wv-aligned.apk"
  KS="$HOME/.android/debug.keystore"
  if [ ! -f "$KS" ]; then
    mkdir -p "$HOME/.android"
    keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias androiddebugkey -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000 >/dev/null
  fi
  "$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --out "$WV/wv-chrome.apk" "$WV/wv-aligned.apk"
fi

log "start agent (demo)"
"$AGENT" --demo --no-tray --config "$WORK/cfg" --panel-dir "$ROOT/web/apps/panel/dist" >"$WORK/agent.out" 2>"$WORK/agent.err" &
AGENT_PID=$!
for _ in $(seq 1 30); do (echo > /dev/tcp/127.0.0.1/47600) 2>/dev/null && break; sleep 1; done
(echo > /dev/tcp/127.0.0.1/47600) 2>/dev/null || fail "agent did not start"

wait_boot
SDK="$(adb shell getprop ro.build.version.sdk | tr -d '\r')"
[ "$SDK" = "24" ] || fail "expected API 24, got '$SDK'"

VER="$(webview_version)"
case "$VER" in
  83.*) ;;
  *)
    log "WebView provider is $VER; installing WebView 83 into /system"
    adb root >/dev/null; sleep 3
    adb remount | grep -q succeeded || fail "adb remount failed (emulator needs -writable-system)"
    adb push "$WV/wv-chrome.apk" /system/app/Chrome/Chrome.apk >/dev/null
    adb reboot; sleep 25
    wait_boot
    VER="$(webview_version)"
    case "$VER" in 83.*) ;; *) fail "WebView is still $VER after the swap" ;; esac
    ;;
esac
log "API $SDK, WebView $VER"

log "install app"
adb install -r "$APK" | grep -q Success || fail "adb install"
for _ in $(seq 1 45); do adb reverse --list | grep -q 'tcp:47600' && break; sleep 2; done
adb reverse --list | grep -q 'tcp:47600' || fail "agent never linked the emulator (no adb reverse rule)"

log "cold start x$RUNS"
TIMES=()
for _ in $(seq 1 "$RUNS"); do
  adb shell am force-stop "$PKG"; sleep 2
  T="$(adb shell am start -W -n "$PKG/.MainActivity" | tr -d '\r' | sed -n 's/^TotalTime: *\([0-9]*\).*/\1/p')"
  [ -n "$T" ] || fail "am start gave no TotalTime"
  TIMES+=("$T"); sleep 3
done
MEDIAN="$(printf '%s\n' "${TIMES[@]}" | sort -n | sed -n "$(( (RUNS + 2) / 2 ))p")"
log "TotalTime ms: ${TIMES[*]} median $MEDIAN"

log "check that the panel shows live data"
adb shell am force-stop "$PKG"; adb logcat -c
adb shell am start -n "$PKG/.MainActivity" >/dev/null
OK=0
for _ in $(seq 1 20); do
  sleep 2
  adb shell uiautomator dump /sdcard/rd-ui.xml >/dev/null 2>&1 || true
  XML="$(adb shell cat /sdcard/rd-ui.xml | tr -d '\r' || true)"
  if grep -q 'text="CPU"' <<<"$XML" && grep -Eq 'text="[0-9]{1,2}:[0-9]{2}' <<<"$XML"; then OK=1; break; fi
done
adb shell screencap -p /sdcard/rd-smoke.png && adb pull /sdcard/rd-smoke.png "$OUT/smoke-latest.png" >/dev/null || true
if adb logcat -d | grep -Eq 'SyntaxError|FATAL EXCEPTION'; then
  fail "page error in logcat: $(adb logcat -d | grep -E 'SyntaxError|FATAL EXCEPTION' | head -n2)"
fi
[ "$OK" = 1 ] || fail "panel did not show the clock and the CPU widget within 40 s (see $OUT/smoke-latest.png)"

echo "RESULT: PASS api=$SDK webview=$VER cold_start_median_ms=$MEDIAN runs=${TIMES[*]}"
