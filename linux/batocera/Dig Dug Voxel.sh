#!/bin/bash
# Starts Dig Dug Voxel from Batocera's Ports.
app="/userdata/system/add-ons/digdug-voxel/digdug-linux-x86_64.AppImage"
log="/userdata/system/logs/digdug-voxel.log"

# Batocera forgets anything saved outside /userdata.
export HOME="/userdata/system"
export XDG_DATA_HOME="${HOME}/.local/share"
export DISPLAY="${DISPLAY:-:0.0}"

# Full screen the first time. After that the game's own menu decides.
settings="${XDG_DATA_HOME}/digdug-voxel/digdug-settings.txt"
if [ ! -f "${settings}" ]; then
    mkdir -p "${settings%/*}"
    printf 'fullscreen = on\nview = voxel\n' > "${settings}"
fi

mkdir -p "${log%/*}"
echo "$(date): starting Dig Dug Voxel" > "${log}"
"${app}" "$@" >> "${log}" 2>&1
echo "$(date): closed (${?})" >> "${log}"
