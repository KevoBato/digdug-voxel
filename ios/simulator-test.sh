#!/bin/bash
# Checks in the iPhone simulator that the app starts, asks for ROMs, and draws
# a made-up level with the graphics card. Pictures go to target/ios/shots.
set -euo pipefail
cd "$(dirname "$0")/.."
bash ios/build.sh simulator
shots=target/ios/shots
id=io.github.digdug-voxel
mkdir -p "$shots"
xcrun simctl list devices available | tee "$shots/devices.txt"
phone=$(grep -E 'iPhone' "$shots/devices.txt" | grep -oE '[0-9A-F]{8}-[0-9A-F-]{27}' | head -1)
xcrun simctl boot "$phone"
xcrun simctl bootstatus "$phone" -b
xcrun simctl install "$phone" target/ios/simulator/DigDug.app

xcrun simctl launch "$phone" "$id"
sleep 15
xcrun simctl io "$phone" screenshot "$shots/setup.png"
xcrun simctl spawn "$phone" launchctl list | grep "$id"

xcrun simctl launch --terminate-running-process --stderr="$PWD/$shots/draw-test.txt" "$phone" "$id" --draw-test
sleep 10
xcrun simctl io "$phone" screenshot "$shots/draw-test.png"
cat "$shots/draw-test.txt"
grep -q "draw test .*passed" "$shots/draw-test.txt"
