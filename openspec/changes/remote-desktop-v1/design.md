# Design

## Context

Greenfield repository; no code exists yet. The shape is set by three constraints discovered while exploring the target machines and platforms:

- The primary development host is Fedora Kinoite 44 with KDE Plasma 6.8 on Wayland, an Ivy Bridge GPU (H.264 encode only, no HEVC/AV1 encoder), no X11, and libei plus working `ScreenCast` and `RemoteDesktop` portals. GStreamer is present but lacks vaapi, x264 and libnice plugins; ffmpeg has no PipeWire input device.
- The author's tailnet carries both user-owned nodes and tagged infrastructure, and the system `tailscaled` (1.104.5) supports Serve, Funnel and Tailscale Services.
- Releases are unsigned, built by GitHub Actions, and Linux is distributed as Flatpak only.

See `proposal.md` for motivation. Behavior is defined by the six specs under `specs/`.

## Goals / Non-Goals

**Goals:**

- One Rust binary per platform that speaks standard WebRTC to a browser, with no server component anywhere.
- Delete authentication entirely: tailnet identity is the credential, tailnet ACLs are the policy.
- Keep the shared code path large and the per-OS code path small: capture and input are the only platform-specific modules.
- Make the first run explainable in a browser page, not a native wizard.

**Non-Goals:**

- No embedded or bundled Tailscale node in v1 (see D1).
- No audio, clipboard, file transfer, multi-monitor compositing, HDR, or 4:4:4.
- No access to locked, logged-out, or pre-login desktops; this is a limitation, not a backlog item.
- No auto-update, telemetry, crash reporting, or account system of any kind.
- No mobile client, and no touch or stylus input model.

## Decisions

### D1. Reuse the system `tailscaled`; do not bundle an implementation

The agent talks to the host's existing `tailscaled` over LocalAPI — a Unix socket on Linux/macOS, a named pipe under `ProtectedPrefix\Administrators` on Windows — for two things: `whois` on the connecting peer, and registering its own `serve` config so the user never runs a Tailscale command.

Alternatives considered:

- **Embedded `tsnet`.** Language-bound (Go), and creates a node the user did not ask for.
- **Bundled `tailscaled --tun=userspace-networking`.** Self-contained and rootless, but adds a second Tailscale node per machine, a login flow, a state directory, and 1-2 weeks of cross-platform process management. Deferred; the LocalAPI boundary keeps it open.
- **Tailscale Services.** Rejected for v1 for three concrete reasons: service MagicDNS names live in the same flat namespace as nodes, so `svc:dev` collides with the node `dev`; a service is always backed by a node, so it does not reduce node count; and service hosts must be tag-authenticated, which a normal user's login cannot be. Services also load-balance across active hosts, which is wrong for "the machine I meant". The narrow-grant benefit (share port 443 without sharing the node) remains attractive as an opt-in mode for tagged machines.

Consequence: on Linux the LocalAPI socket is root-owned, so the first run needs a one-time `tailscale set --operator=$USER`; the agent detects the failure and prints that exact command. Flatpak cannot elevate, so this is the documented path rather than a workaround.

### D2. WebRTC for transport, `str0m` for the implementation

The browser gets a normal WebRTC video track and renders it in a `<video>` element. `str0m` is chosen because it is sans-IO and sample-oriented: the pipeline hands it encoded access units and it produces RTP, runs BWE and TWCC, and needs no TURN because the path is already a tailnet.

Alternatives:

- **`webrtc-rs`.** Higher-level and faster to wire (`TrackLocalStaticSample`), but a bigger surface and less direct control over pacing and playout.
- **WebTransport + WebCodecs.** Lowest achievable latency and total control over playout, but requires building congestion control, loss recovery, and a canvas render path. Explicitly deferred; the encoder and RTP layers stay clean enough to add it later.

A one-day spike validates `str0m` + H.264 end-to-end with synthetic frames before the capture work starts, because `str0m`'s H.264 payloader is the least-proven part of this stack.

### D3. One encoder API: `libavcodec` via `ffmpeg-next`

`libavcodec` exposes `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_videotoolbox`, `h264_vaapi` and `h264_mf` behind a single API, which collapses four platform encoders into one module. Software fallback uses OpenH264.

Build with an LGPL configuration and no GPL components (no x264), so the project can be published without becoming GPL. OpenH264 is BSD with Cisco-hosted binaries and is the software path.

Alternatives: platform SDKs directly (four separate encoder modules, four sets of hardware quirks) and GStreamer (a plugin dependency per OS plus an ostree layering step on the dev host).

Encoder settings: no B-frames, no lookahead, intra-refresh in steady state, `zerolatency`-equivalent tuning, and CBR-ish rate control driven by the transport estimate.

### D4. Capture is per-OS; everything downstream is shared

| platform | capture | notes |
|---|---|---|
| Linux | Portal `ScreenCast` + PipeWire | X11/XTest, uinput and kmsgrab are all excluded by the Flatpak-only decision |
| Windows | DXGI Desktop Duplication | reinitialize on `DXGI_ERROR_ACCESS_LOST` |
| macOS | ScreenCaptureKit | requires a real app bundle for TCC attribution |

Windows and macOS start on top of `scap`, which already wraps both behind one `Capturer` trait, to avoid writing two backends before the pipeline is proven. `scap` sits behind a project-owned `Capture` trait so either backend can be replaced without touching the pipeline.

Frames are delivered as BGRA, converted with `swscale` and uploaded to the hardware encoder. **No DMA-BUF zero-copy in v1**: it costs a memcpy of a few milliseconds at 4K and deletes a large amount of EGL/libva surface-management code. The Linux PipeWire consumer negotiates memory-mapped buffers rather than DMA-BUF for the same reason.

### D5. Input is evdev-shaped, injected per platform

The browser reports `KeyboardEvent.code` (physical position), which maps to Linux evdev key codes, Windows scan codes, and macOS virtual key codes. Using physical positions rather than characters makes the host's own layout authoritative and avoids maintaining per-layout tables.

| platform | injection |
|---|---|
| Linux | portal `RemoteDesktop` notify calls, in the same portal session used for capture |
| Windows | `SendInput` |
| macOS | `CGEventPost` |

All three are absolute-capable for pointer positioning; relative mode is implemented by accumulating deltas between frames rather than requiring a platform-specific captured-pointer API.

On Wayland the portal session is opened once at agent start and kept alive for the process lifetime, because re-requesting it on every connection would produce a consent dialog per session. The cost is one dialog per agent restart, which is documented in onboarding.

### D6. The host has no GUI toolkit

Setup and status are a locally served page; first launch opens it in the default browser. This removes an entire dependency class (window toolkits, tray libraries, per-OS menu code), keeps the UI in the same language as the client, and matches a model users already know from Syncthing. A tray or menu-bar icon is a later addition that changes no protocol.

### D7. The cursor is drawn client-side

Portal metadata on Linux and cursor queries on Windows/macOS give position and shape; the client renders the pointer. This is crisper than compositing into capture, avoids cursor lag behind the video, and keeps the pointer responsive while frames are in flight. v1 may start with the portal's embedded cursor on Linux and move to metadata, but the datachannel message shape is defined from the start so the client does not change.

### D8. Session policy is one approval, one controller

`whois` resolves the peer's login or tag at connection time. The agent compares against an allowlist (config, default: any user device that can reach it), then requires an explicit host approval unless auto-approval is configured for that peer. Only one controller may exist; a second peer is refused as busy rather than queued, which keeps the input path single-writer and eliminates a whole class of arbitration bugs.

### D9. Signaling rides the same origin over WebSocket

The agent serves one origin: embedded assets, `/ws` for signaling and control, and WebRTC media over UDP. SDP and ICE trickle over the WebSocket; there is no separate signaling service, no TURN, and no STUN (the tailnet addresses are already reachable). The `serve` proxy terminates TLS, so the agent itself speaks plain HTTP on loopback and holds no certificates.

### D10. Releases are built per-platform and honestly unsigned

| platform | artifact | friction |
|---|---|---|
| Windows | NSIS installer | SmartScreen: More info -> Run anyway |
| macOS | `.dmg` with universal `.app` | Gatekeeper: right-click Open |
| Linux | `.flatpak` bundle | one `flatpak install --user` command |

The only place unsignedness costs more than a click is macOS TCC: permissions attach to the code-signing identity, so an ad-hoc signed bundle re-prompts for Screen Recording and Accessibility on every rebuild. Every build is therefore signed with **one stable self-signed certificate** whose key lives in CI secrets. Gatekeeper still warns - the project is not paying Apple - but grants survive upgrades, which is what makes the tool usable as a personal daily driver.

## Risks / Trade-offs

- **Wayland portal consent per agent restart** -> keep one portal session alive for the process lifetime; document that a restart needs one click. If `restore_token` support turns out to persist across restarts on KDE and GNOME, adopt it.
- **`scap` is a third-party dependency on the two hardest backends** -> keep it behind the project's `Capture` trait; DXGI and ScreenCaptureKit replacements are local changes.
- **`str0m`'s H.264 path is the least-proven link** -> spike with synthetic frames before capture work; `webrtc-rs` is the fallback with a known cost of a few hundred lines of rewrite.
- **Ivy Bridge hardware encoding is weak** -> the development host will exercise the software fallback constantly, which is a feature: it keeps the fallback honest.
- **4:2:0 H.264 makes text slightly soft** -> accept for v1; VP9 4:4:4 and HEVC are the documented upgrade path, and browser H.264 in WebRTC is 4:2:0 regardless of what the encoder supports.
- **Browser-keyboard limits are real** (`Ctrl+W`, `Alt+F4`, OS-level chords) -> keyboard capture plus a documented release key; the client names combinations it cannot forward instead of swallowing them.
- **Relayed sessions feel bad** -> the client shows direct vs relayed, and adaptation caps bitrate so a relayed session degrades instead of stalling.
- **Flatpak + LocalAPI is unusual** -> the sandbox needs socket access and the operator grant; both are validated by a spike before the Flatpak manifest is written.
- **LGPL compliance** -> ship the licence texts and the relinkable objects the LGPL asks for; avoid GPL components entirely.
- **Unsigned releases will be flagged by some users** -> state it plainly in the README and release notes rather than implying trust.

## Migration Plan

No migration: the repository is new and the agent stores nothing but its config file. Rollback is uninstalling the app; tailnet state is limited to whatever `serve` config the agent registered, which `tailscale serve reset` clears.

Delivery order is the Linux/Flatpak vertical slice first — fewest moving parts, and it dogfoods on the development host — then Windows, then macOS.

## Open Questions

- Whether to publish an ostree repository for the Flatpak so `flatpak update` works, or keep re-installing a bundle. Deferred; no behavior depends on it.
- Whether 120 Hz capture is worth a spec once 60 fps is stable on all three platforms.
- Whether to add a fallback for peers who have no Tailscale account at all. Out of scope unless the share story demands it.
