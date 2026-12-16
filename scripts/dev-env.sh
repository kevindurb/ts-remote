#!/usr/bin/env bash
# Point pkg-config and the loader at an LGPL ffmpeg + PipeWire sysroot.
#
# Usage:
#   source scripts/dev-env.sh [sysroot]
#
# The sysroot is assembled once with the steps in docs/dev-environment.md.
# Nothing here is needed in CI or in the Flatpak build, which get their
# dependencies from the build image.

set -a

FFMPEG_SYSROOT="${1:-${FFMPEG_SYSROOT:-$HOME/.cache/ts-remote/sysroot}}"

if [ ! -d "$FFMPEG_SYSROOT/usr/lib64/pkgconfig" ]; then
    echo "dev-env: no pkg-config tree under $FFMPEG_SYSROOT" >&2
    echo "dev-env: build one with docs/dev-environment.md" >&2
    return 1 2>/dev/null || exit 1
fi

export PKG_CONFIG_SYSROOT_DIR="$FFMPEG_SYSROOT"
export PKG_CONFIG_PATH="$FFMPEG_SYSROOT/usr/lib64/pkgconfig:$FFMPEG_SYSROOT/usr/share/pkgconfig"
# The samba private libraries live in lib64/samba; linker and loader both
# need them when libavformat is linked (Fedora builds it with smbclient).
export LIBRARY_PATH="$FFMPEG_SYSROOT/usr/lib64:$FFMPEG_SYSROOT/usr/lib64/samba${LIBRARY_PATH:+:$LIBRARY_PATH}"
export LD_LIBRARY_PATH="$FFMPEG_SYSROOT/usr/lib64:$FFMPEG_SYSROOT/usr/lib64/samba${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export FFMPEG_SYSROOT

set +a
