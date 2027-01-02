#!/bin/bash
# Builds the Android app, target/android/DigDug.apk, signed with a debug key.
#   android/build.sh               for 64-bit ARM
#   ABIS="arm64-v8a x86_64" android/build.sh
# Needs Rust, a JDK, and Android's SDK (ANDROID_HOME) with a platform, build
# tools and the NDK. ANDROID_JAR, BUILD_TOOLS and NDK_BIN can name those parts.
set -euo pipefail
cd "$(dirname "$0")/.."

newest() { ls -d "$@" 2>/dev/null | sort -V | tail -1; }
sdk=${ANDROID_HOME:-}
jar=${ANDROID_JAR:-$(newest "$sdk"/platforms/android-[0-9][0-9]/android.jar)}
tools=${BUILD_TOOLS:-$(newest "$sdk"/build-tools/[0-9]*)}
ndk=${NDK_BIN:-$(newest "$sdk"/ndk/*/toolchains/llvm/prebuilt/*/bin)}
for part in "$jar" "$tools" "$ndk"; do
    [ -e "$part" ] || { echo "Part of Android's SDK is missing: a platform, build tools or the NDK" >&2; exit 1; }
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
IFS=. read -r major minor patch <<<"$version"
rm -rf target/android
out=target/android
apk=$out/DigDug.apk
mkdir -p $out/{apk,work/classes}

for abi in ${ABIS:-arm64-v8a}; do
    case $abi in
        arm64-v8a) arch=aarch64 ;;
        x86_64) arch=x86_64 ;;
        *) echo "Unknown ABI $abi" >&2; exit 1 ;;
    esac
    rustup target add "$arch-linux-android"
    cargo rustc --locked --release --lib --crate-type staticlib --target "$arch-linux-android"
    mkdir -p "$out/apk/lib/$abi"
    "$ndk/$arch-linux-android26-clang" -shared -fPIC -O2 -Wall -Werror -Wl,-soname,libgame.so -Wl,--gc-sections -Wl,-s \
        -Wl,--no-undefined -Wl,-z,max-page-size=16384 -Wl,--exclude-libs,ALL android/bridge.c \
        "target/$arch-linux-android/release/libdigdug_re.a" -lGLESv3 -llog -ldl -lm -o "$out/apk/lib/$abi/libgame.so"
done

javac --release 8 -Xlint:all,-options,-deprecation,-classfile -classpath "$jar" -d $out/work/classes android/java/kbato/voxel/*.java
"$tools/d8" --release --min-api 26 --lib "$jar" --output $out/apk $(find $out/work/classes -name '*.class')
"$tools/aapt" package -f -M android/AndroidManifest.xml -S android/res -I "$jar" --min-sdk-version 26 \
    --target-sdk-version 31 --version-name "$version" --version-code $((major * 10000 + minor * 100 + patch)) \
    -F $out/work/unsigned.apk $out/apk
"$tools/zipalign" -f 4 $out/work/unsigned.apk $out/work/aligned.apk

key=${DEBUG_KEY:-$HOME/.android/debug.keystore}
if [ ! -f "$key" ]; then
    mkdir -p "$(dirname "$key")"
    keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey -keyalg RSA \
        -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey \
    --v4-signing-enabled false --out "$apk" $out/work/aligned.apk
"$tools/apksigner" verify "$apk"
echo "Built $apk ($(du -h "$apk" | cut -f1))"
