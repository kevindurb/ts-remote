# Tasks

## 1. Foundation and spikes

- [x] 1.1 Create the cargo workspace with one binary crate and platform-specific modules, and verify `cargo build` and `cargo clippy -- -D warnings` pass
- [x] 1.2 Add the dependency set chosen in design D2/D3/D4 and verify `cargo build --release` succeeds with an LGPL-only ffmpeg feature set and no GPL components in `cargo tree`
- [x] 1.3 Spike `str0m` end-to-end with synthetic H.264 frames, and verify a browser receives and plays a track from a throwaway test page
- [ ] 1.4 Spike the Wayland portal for a combined `ScreenCast` + `RemoteDesktop` session, and verify frames arrive and a pointer move lands on the host; record the consent behavior in a short note
- [x] 1.5 Build a latency test pattern (millisecond counter rendered on the host), and verify it is readable enough to film both screens for a glass-to-glass measurement

## 2. Signaling and session core

- [x] 2.1 Serve embedded assets and `/ws` from one axum server on loopback, and verify `curl` returns the client and a websocket echo round-trips
- [x] 2.2 Query peer identity through LocalAPI `whois`, and verify an allowlisted login is admitted and an unlisted one is refused with the peer identity named
- [x] 2.3 Register the agent's own `serve` config at startup through LocalAPI, and verify it appears in `tailscale serve status` and the URL is shown on the status page
- [x] 2.4 Handle the missing-operator case by displaying the exact `tailscale set --operator` command and falling back to a local bind, and verify both paths by removing the permission
- [x] 2.5 Implement SDP/ICE signaling over `/ws`, and verify a peer connection reaches connected state and renders a test track
- [x] 2.6 Enforce one approved controller with host consent and a timeout, and verify a second peer is refused as busy and an unanswered request is denied
- [ ] 2.7 Report direct versus relayed transport, and verify the reported state matches `tailscale status` when a session is forced through DERP

## 3. Web client

- [x] 3.1 Build the client shell with explicit states for waiting, streaming, refused, busy, permission-blocked, locked and disconnected, and verify each state renders from a query flag
- [x] 3.2 Add the video surface and a stats overlay, and verify frame rate, bitrate, resolution and round-trip time update during playback
- [ ] 3.3 Request fullscreen and keyboard capture on approval with a visible release control, and verify releasing stops host input
- [x] 3.4 Add reconnect with bounded backoff, and verify a dropped websocket resumes the session without a new approval and reports a real end when the host ends it
- [ ] 3.5 Add quality presets that apply without reconnecting and persist across reloads, and verify the selected preset is restored and active
- [x] 3.6 Detect mobile browsers and show the unsupported message without starting a session, and verify with a simulated user agent
- [x] 3.7 Confirm the client loads with no third-party requests, and verify the devtools network panel shows same-origin only
- [x] 3.8 Document the browser combinations that cannot be forwarded, and verify the client names them instead of dropping them silently

## 4. Linux capture and encoding

- [ ] 4.1 Consume the portal's PipeWire stream into BGRA frames, and verify a dumped frame matches the desktop
- [ ] 4.2 Convert frames and encode with VAAPI, and verify the decoded result plays back correctly and the active encoder is reported
- [x] 4.3 Add OpenH264 software fallback, and verify a forced fallback produces watchable 1080p30 while staying within the documented CPU budget
- [ ] 4.4 Enumerate displays and allow switching mid-session, and verify each display is listed and the stream continues after a switch
- [ ] 4.5 Tune the encoder for latency (no B-frames, no lookahead, intra-refresh), and verify `ffprobe` shows no B-frames and recovery after simulated packet loss works
- [x] 4.6 Implement frame dropping and capacity-driven adaptation, and verify under `tc netem` throttling that bitrate and frame rate fall without delaying frames
- [ ] 4.7 Reinitialize capture on resolution change and session lock, and verify streaming resumes after a display mode change and after unlock

## 5. Linux input

- [x] 5.1 Map browser key positions to evdev codes, and verify unit tests cover letters, punctuation, modifiers and non-US positions
- [ ] 5.2 Inject keyboard and absolute pointer events through the portal session, and verify typing into an editor and clicking a target both land correctly
- [ ] 5.3 Add relative pointer mode, and verify a drag continues across display boundaries without viewport clamping
- [ ] 5.4 Release held keys on disconnect and focus loss, and verify no modifier remains stuck after killing the client
- [x] 5.5 Send cursor position and shape over the data channel, and verify the client cursor moves between frames and updates its shape
- [ ] 5.6 Report input suspension on secure surfaces, and verify the client shows the suspended state when an elevation prompt takes the desktop

## 6. Host agent lifecycle

- [x] 6.1 Implement the setup page with per-OS permission detection, and verify a missing permission blocks session start and clears without reinstalling
- [ ] 6.2 Add autostart at login for each platform, and verify the agent starts after a fresh login with no elevation prompt
- [x] 6.3 Enforce a single instance, and verify a second launch opens the existing status page and creates no second listener
- [x] 6.4 Implement optional config parsing with strict validation, and verify defaults work with no file and an invalid key fails with the key named
- [x] 6.5 Add the quit control and version display, and verify the process exits, the session ends, and the version matches the build
- [ ] 6.6 Write the first-run guide, and verify the documented steps work on a machine that has never run the agent

## 7. Flatpak packaging

- [ ] 7.1 Write the manifest with portal and network permissions and no host filesystem access, and verify it builds with `flatpak-builder`
- [ ] 7.2 Grant sandbox access to the LocalAPI socket, and verify `whois` and `serve` registration work after `tailscale set --operator`, with the documented error when it is absent
- [ ] 7.3 Verify portal capture and input inside the sandbox, and confirm consent dialogs name the app ID and no extra permission is requested
- [ ] 7.4 Add Flatpak autostart, and verify the agent starts at login on a clean install
- [ ] 7.5 Write Flatpak install instructions, and verify the documented command works on a clean VM

## 8. Windows backend

- [ ] 8.1 Capture the desktop through DXGI, and verify frames arrive on a Windows VM
- [ ] 8.2 Select a hardware encoder with a Media Foundation fallback, and verify the active encoder is reported on hardware that supports and lacks one
- [ ] 8.3 Inject keyboard and absolute pointer input with `SendInput`, and verify typing and clicking land correctly and the suspended state is reported at an elevation prompt
- [ ] 8.4 Recover from `DXGI_ERROR_ACCESS_LOST`, and verify streaming resumes after a resolution change and after the display sleeps
- [ ] 8.5 Build the NSIS installer with autostart, and verify install, run and uninstall on a clean VM following the documented SmartScreen steps

## 9. macOS backend

- [ ] 9.1 Capture through ScreenCaptureKit, and verify frames arrive on Apple Silicon
- [ ] 9.2 Encode with VideoToolbox, and verify the active encoder is reported and playback is correct
- [ ] 9.3 Inject input with `CGEventPost`, and verify typing and pointer motion work and the missing-Accessibility state is gated
- [ ] 9.4 Produce a universal app bundle and disk image, and verify `lipo -info` reports both architectures and the app launches from the image
- [ ] 9.5 Sign every build with the stable self-signed identity in CI, and verify an upgrade keeps Screen Recording and Accessibility grants without re-prompting

## 10. Release pipeline

- [ ] 10.1 Add the tag-triggered matrix that builds the Windows installer, macOS disk image and Flatpak bundle, and verify all three attach to one release with checksums
- [ ] 10.2 Make a failed platform fail the release, and verify the release is not published when one build breaks
- [ ] 10.3 Write the README covering install, unsigned warnings and the locked-desktop limitation, and verify every documented step on a clean machine per platform
- [ ] 10.4 Verify the status page version matches the release tag on each artifact

## 11. Integration checks

- [ ] 11.1 Run the Linux end-to-end acceptance: URL to 1080p60 stream with working keyboard and pointer, and record a glass-to-glass measurement under 100 ms on a direct path
- [ ] 11.2 Run the same acceptance on Windows from a clean VM install
- [ ] 11.3 Run the same acceptance on macOS from a clean disk-image install
- [ ] 11.4 Force a relayed path and verify the client reports it and degrades quality instead of stalling

## Workflow follow-up

- Archive the change after the acceptance checks pass and the project's review requirements are satisfied.
- Verify the archived specs appear under `openspec/specs/` with the purposes from the deltas.
