# Flatpak

Builds the agent as a single Flatpak with the portal and network permissions
it needs and no host filesystem access.

```sh
flatpak-builder --repo=repo --force-clean build \
  packaging/flatpak/io.github.kevindurb.TsRemote.json
flatpak build-bundle repo ts-remote.flatpak io.github.kevindurb.TsRemote
flatpak install --user ts-remote.flatpak
```

The manifest builds three dependencies inside the sandbox:

- **openh264** — the software H.264 encoder (BSD).
- **ffmpeg** — LGPL configuration with only avcodec, avformat, avutil and
  swscale, linked against openh264.
- **libclang** — `ffmpeg-sys-next` runs bindgen, which needs `libclang`; the
  SDK does not ship it, so the Fedora `clang-libs` and `llvm-libs` packages are
  unpacked for the app module only and removed from `/app` afterwards. The
  same applies to `libedit` and `libxml2`, which `libLLVM` links.

`BINDGEN_EXTRA_CLANG_ARGS` points at the SDK's GCC headers because the Fedora
`libclang` does not carry clang's builtin include directory.

The PipeWire dependency is behind the `linux-capture` feature, which is off in
this manifest: the capture pipeline is not implemented yet, and the SDK has no
PipeWire headers. When capture lands, add a PipeWire module or the dev
packages and enable the feature.

Permissions:

| Permission | Why |
|---|---|
| `--share=network` | WebRTC media and the loopback HTTP origin |
| `--socket=wayland` | the desktop session the portal captures |
| `--device=dri` | hardware encoding, once VAAPI upload exists |
| `--talk-name=org.freedesktop.portal.Desktop` | ScreenCast, RemoteDesktop, OpenURI |

No `--filesystem` entry: the LocalAPI socket grant (7.2) will be added when
the agent is tested inside the sandbox with Tailscale.
