#!/usr/bin/env bash
# Inspect only the debug application, without running commands in the guest,
# installing packages, changing permissions or extracting user data.
set -euo pipefail
pkg=dev.exocode.exocode_mobile.debug
adb_cmd=(adb)
if [[ -n ${ANDROID_SERIAL:-} ]]; then adb_cmd+=(-s "$ANDROID_SERIAL"); fi
state=${1:-running}
case $state in running|stopped) ;; *) echo "Expected running or stopped" >&2; exit 2;; esac
shell() { "${adb_cmd[@]}" shell "$@" | tr -d '\r'; }
[[ $("${adb_cmd[@]}" get-state) == device ]] || { echo 'Connect one authorized Android device.' >&2; exit 1; }
echo "SDK $(shell getprop ro.build.version.sdk), ABIs $(shell getprop ro.product.cpu.abilist)"
shell pm path "$pkg" | grep -q '^package:' || { echo 'Debug APK missing.' >&2; exit 1; }
services=$(shell dumpsys activity services "$pkg")
if grep -q 'ServiceRecord{.*AgentService' <<<"$services"; then
    [[ $state == running ]] || { echo 'AgentService remains active.' >&2; exit 1; }
    grep -Eq 'isForeground=true|foregroundId=3001' <<<"$services" ||
        { echo 'AgentService is present but foreground status was not verified.' >&2; exit 1; }
    pid=$(shell pidof "$pkg:engine" || true)
    [[ $pid =~ ^[0-9]+$ ]] || { echo 'Expected one private engine process.' >&2; exit 1; }
    echo "Engine PID $pid. Repeat after closing the window to check process continuity."
    echo 'AgentService is in the foreground. Check the connected status in the app and run a file task.'
else
    [[ $state == stopped ]] || { echo 'AgentService is missing. Check setup and notification permission.' >&2; exit 1; }
    echo 'AgentService is absent. Verify the app also reports Stopped.'
fi
