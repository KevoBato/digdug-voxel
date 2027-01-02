#!/bin/bash
# Starts target/android/DigDug.apk, built with ABIS=x86_64, on a square 720 by
# 720 screen in the emulator, and checks that it draws. Needs KVM. Pictures
# and the log go to target/emulator. No ROMs are used.
set -euo pipefail
cd "$(dirname "$0")/.."
image="system-images;android-31;default;x86_64"
sdk=$ANDROID_HOME
tools=$sdk/cmdline-tools/latest/bin
out=target/emulator
app=io.github.kevobato.digdugvoxel
adb=$sdk/platform-tools/adb
mkdir -p $out
[ -w /dev/kvm ] || sudo chmod a+rw /dev/kvm

# Asks nothing: a license not yet accepted stops it here.
"$tools/sdkmanager" --install emulator platform-tools "$image" </dev/null >$out/sdk.log
export ANDROID_AVD_HOME=$PWD/$out/avd
mkdir -p "$ANDROID_AVD_HOME"
echo no | "$tools/avdmanager" create avd -n square -k "$image" --force >/dev/null
"$sdk/emulator/emulator" -avd square -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect \
    -skin 720x720 -memory 2560 >$out/emulator.log 2>&1 &
trap '"$adb" logcat -d >$out/logcat.txt || true; "$adb" emu kill || true; rm -rf target/emulator/avd' EXIT
timeout 300 "$adb" wait-for-device shell 'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done'
sleep 10
"$adb" shell wm size

picture() { "$adb" exec-out screencap -p >"$out/$1.png"; }
running() { "$adb" shell pidof $app >/dev/null || { echo "The app stopped: $1" >&2; exit 1; }; }

"$adb" install target/android/DigDug.apk
"$adb" shell am start -W -n $app/kbato.voxel.MainActivity
sleep 5
running "asking for ROMs"
picture needs-roms
"$adb" shell am force-stop $app
"$adb" shell am start -W -n $app/kbato.voxel.MainActivity --ez draw-test true
sleep 10
running "drawing"
picture drawn
# Away and back again.
"$adb" shell input keyevent HOME
sleep 3
"$adb" shell am start -W -n $app/kbato.voxel.MainActivity
sleep 5
running "coming back"
picture back
"$adb" logcat -d -s voxel | tee $out/voxel.txt
grep -q "draw test .*: passed" $out/voxel.txt
