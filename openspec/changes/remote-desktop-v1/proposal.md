# Proposal

## Why

Remote access today forces a choice between cloud-dependent products that require accounts, relays and a vendor in the loop (Parsec, RustDesk, TeamViewer) and per-OS server stacks (VNC, RDP) with their own password model and a native client to install. On a tailnet, identity, authorization and transport already exist, and a browser is present on every device. Nothing combines those three: tailnet-native access with no accounts, a client that is just a URL, and one small binary on the host.

This is a personal tool built in the open. The goal is a remote desktop that is small enough to read in an evening, requires no service to operate, and is pleasant enough to use daily across the author's own Linux, Windows and macOS machines.

## What Changes

- Introduce a single-binary host agent in Rust that captures the desktop, encodes it with hardware H.264, and serves it to any browser over WebRTC.
- Authorize purely by tailnet identity: no accounts, no passwords, no pairing codes. The agent reads peer identity from the system `tailscaled` over LocalAPI and registers its own `serve` config, so the user never runs a Tailscale command.
- Add a browser client that is embedded in the binary, built from plain ES modules with no bundler and no third-party runtime: one video element, one data channel, keyboard/mouse capture, connection stats.
- Add platform backends for capture and input injection: Linux via XDG Desktop Portal (ScreenCast + RemoteDesktop), Windows via DXGI Desktop Duplication and `SendInput`, macOS via ScreenCaptureKit and `CGEventPost`.
- Add a first-run onboarding flow implemented as a local web page rather than a GUI toolkit, including per-OS permission guidance, Tailscale presence, autostart, and a shareable URL/QR.
- Add a GitHub Actions release pipeline producing a Windows installer, a macOS `.dmg`, and a Flatpak bundle from a single tag. Releases are unsigned by policy; macOS builds are signed with a self-signed identity so TCC grants survive updates.
- Explicitly exclude from v1: audio, clipboard, file transfer, multi-monitor, HDR/4:4:4, mobile clients, auto-update, and any access to a locked or logged-out desktop.

## Capabilities

### New Capabilities

- `tailnet-access`: how a peer is identified and authorized, how the service address is published, and the lifetime and consent rules for a session.
- `host-agent`: the host process lifecycle — onboarding, permission acquisition, autostart, status page, and platform support guarantees.
- `screen-stream`: capture to browser delivery — source selection, encoding, adaptive quality, latency budget, and the client render path.
- `input-control`: keyboard and pointer semantics — scancode mapping, absolute and relative motion, cursor rendering, and injection limits.
- `web-client`: the browser session experience — connect, fullscreen, keyboard capture, reconnect, and diagnostics.
- `distribution`: release artifacts and install paths per platform, including what an unsigned install costs the user.

### Modified Capabilities

None. This is the first change in the repository.

## Impact

- New codebase: Rust workspace with per-platform modules for capture, encoding, input and tailscale access; one embedded web client.
- Runtime dependencies: system `tailscaled` (required), `libavcodec` (bundled), Flatpak runtime on Linux.
- No existing systems, APIs, or data are affected. No persistence: configuration is a single file or none; there is no database and no server-side state.
- Operational impact is limited to tailnet ACLs and, on Linux, a one-time `tailscale set --operator` grant.
- Distribution impact: three release artifacts per tag, one Flatpak repository location, and a documented manual install path for each OS.
