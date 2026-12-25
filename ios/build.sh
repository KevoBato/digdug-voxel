#!/bin/bash
# Builds the iPhone app on a Mac with Xcode and Rust.
#   ios/build.sh             target/ios/DigDug.ipa, unsigned, for sideloading
#   ios/build.sh simulator   target/ios/simulator/DigDug.app
set -euo pipefail
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=15.0

if [ "${1:-}" = simulator ]; then
    rust=aarch64-apple-ios-sim sdk=iphonesimulator clang=arm64-apple-ios15.0-simulator out=target/ios/simulator
else
    rust=aarch64-apple-ios sdk=iphoneos clang=arm64-apple-ios15.0 out=target/ios/Payload
fi
rustup target add "$rust"
cargo rustc --locked --release --lib --crate-type staticlib --target "$rust"

app="$out/DigDug.app"
rm -rf "$out"
mkdir -p "$app"
frameworks=()
for f in UIKit Foundation GLKit OpenGLES QuartzCore CoreGraphics AVFoundation GameController UniformTypeIdentifiers; do
    frameworks+=(-framework "$f")
done
xcrun -sdk "$sdk" clang -target "$clang" -O2 -fobjc-arc -Wall -Wno-deprecated-declarations -Werror=objc-method-access \
    ios/main.m "target/$rust/release/libdigdug_re.a" "${frameworks[@]}" -Wl,-dead_strip -o "$app/DigDug"
cp ios/Info.plist ios/icons/*.png "$app/"
plutil -replace DTPlatformName -string "$sdk" "$app/Info.plist"
plutil -replace DTSDKName -string "$sdk$(xcrun -sdk "$sdk" --show-sdk-version)" "$app/Info.plist"

if [ "$sdk" = iphonesimulator ]; then
    codesign --force --sign - "$app"
    echo "Built $app"
else
    strip -x "$app/DigDug"
    # Sideloading apps sign it with your own Apple ID.
    (cd target/ios && rm -f DigDug.ipa && zip -qr DigDug.ipa Payload)
    echo "Built target/ios/DigDug.ipa"
fi
