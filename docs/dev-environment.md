# Development environment

The agent links `libavcodec` (LGPL configuration, no GPL components) and, on
Linux, `libpipewire-0.3`. Fedora Kinoite ships the runtime libraries but not
the development headers, and its `ffmpeg` package is GPL-configured, so local
builds use an LGPL `ffmpeg-free` sysroot extracted from Fedora packages.

`cargo build` fails with "Package libavcodec was not found in the pkg-config
search path" until this sysroot exists.

## Build the sysroot

```sh
mkdir -p /tmp/rpms "$HOME/.cache/ts-remote/sysroot"

# Download ffmpeg-free and PipeWire with their dependencies.
sudo podman run --rm -v /tmp/rpms:/out:z fedora:44 \
  dnf -y -q download --resolve --alldeps --destdir /out \
  ffmpeg-free-devel pipewire-devel

# Extract into the sysroot. RPMs set read-only directory modes, so extract
# each package into a staging directory, make it writable, then merge.
for f in /tmp/rpms/*.x86_64.rpm /tmp/rpms/*.noarch.rpm; do
  rm -rf /tmp/stage && mkdir -p /tmp/stage
  rpm2cpio "$f" | (cd /tmp/stage && cpio -idm --quiet)
  chmod -R u+w /tmp/stage
  cp -a /tmp/stage/. "$HOME/.cache/ts-remote/sysroot/"
done
rm -rf /tmp/stage
```

`ffmpeg-free-devel` resolves to `libavcodec-free-devel` 8.1 and friends: an
LGPL build with VAAPI, NVENC, QSV, Media Foundation and VideoToolbox encoders,
and `libopenh264` for software H.264.

## Build

```sh
source scripts/dev-env.sh
cargo build
```

The script sets `PKG_CONFIG_SYSROOT_DIR`, `PKG_CONFIG_PATH`, `LIBRARY_PATH`
and `LD_LIBRARY_PATH`, so both compilation and running the debug binary use the
LGPL libraries rather than Fedora's GPL `ffmpeg`. Fedora's `libavformat` links
`libsmbclient`, whose private Samba libraries live in `usr/lib64/samba`; the
script adds that directory to both search paths.

## Licence check

The Rust dependency graph must not contain GPL crates:

```sh
cargo tree | grep -Ei 'gpl|x264|x265'   # no output expected
```

The ffmpeg feature set is LGPL because it comes from `ffmpeg-free` and no
`build-license-gpl` feature is enabled. OpenH264 is BSD.
