#!/bin/bash
# Builds the Linux AppImage, target/linux/digdug-linux-x86_64.AppImage.
#   linux/build.sh packages   first installs what it needs (Ubuntu, as root)
#   linux/build.sh
# Run it on Ubuntu 22.04, or in its container: a program built on a newer
# system doesn't start on older ones.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" = packages ]; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends build-essential ca-certificates cmake curl file git patchelf \
        desktop-file-utils libasound2-dev libpulse-dev libpipewire-0.3-dev libudev-dev libdbus-1-dev
    exit
fi

out=target/linux
app=$out/AppDir
mkdir -p "$out/downloads"

# fetch NAME URL SHA256
fetch() {
    local file=$out/downloads/$1
    [ -f "$file" ] || curl -fsSL --retry 4 -o "$file" "$2"
    echo "$3  $file" | sha256sum -c --quiet
}
sdl=2.32.10
github=https://github.com
fetch SDL2.tar.gz "$github/libsdl-org/SDL/releases/download/release-$sdl/SDL2-$sdl.tar.gz" \
    5f5993c530f084535c65a6879e9b26ad441169b3e25d789d83287040a9ca5165
fetch appimagetool "$github/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage" \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch runtime "$github/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64" \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

# Only sound and controllers. It opens PipeWire and the rest while running,
# so it starts where they are missing.
if [ ! -f "$out/sdl/libSDL2-2.0.so.0" ]; then
    rm -rf "$out/sdl" "$out/SDL2-$sdl"
    tar -xzf "$out/downloads/SDL2.tar.gz" -C "$out"
    cmake -S "$out/SDL2-$sdl" -B "$out/sdl" -DCMAKE_BUILD_TYPE=Release -DSDL_STATIC=OFF -DSDL_TEST=OFF \
        -DSDL_VIDEO=OFF -DSDL_RENDER=OFF -DSDL_PIPEWIRE=ON -DSDL_PULSEAUDIO=ON -DSDL_ALSA=ON
    cmake --build "$out/sdl" -j"$(nproc)"
fi

cargo build --locked --release --bin digdug

rm -rf "$app"
mkdir -p "$app/usr/bin" "$app/usr/lib" "$app/usr/share/licenses/SDL2"
cp target/release/digdug "$app/usr/bin/"
cp -L "$out/sdl/libSDL2-2.0.so.0" "$app/usr/lib/"
cp "$out/SDL2-$sdl/LICENSE.txt" "$app/usr/share/licenses/SDL2/"
strip "$app/usr/bin/digdug" "$app/usr/lib/libSDL2-2.0.so.0"
cp linux/digdug-voxel.desktop "$app/"
cp "ios/icons/AppIcon60x60@3x.png" "$app/digdug-voxel.png"
ln -s digdug-voxel.png "$app/.DirIcon"
# Starting it by its own name lets others find it: Batocera ends it that way.
printf '#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/usr/bin/digdug" "$@"\n' > "$app/AppRun"
chmod +x "$app/AppRun"

# The system must have everything the program is linked to: only glibc.
if objdump -p "$app"/usr/bin/digdug "$app"/usr/lib/*.so* | grep NEEDED |
    grep -vE ' (libc|libm|libdl|libpthread|librt|libgcc_s|ld-linux-x86-64)\.so'; then
    echo "The program needs the libraries above, which not every system has." >&2
    exit 1
fi

chmod +x "$out/downloads/appimagetool"
image=$out/digdug-linux-x86_64.AppImage
ARCH=x86_64 "$out/downloads/appimagetool" --appimage-extract-and-run --no-appstream \
    --runtime-file "$out/downloads/runtime" "$app" "$image"
echo "Built $image"
