# Portal consent behaviour (observed 2026-12-16)

Host: Fedora Kinoite 44, Plasma on Wayland.
Portal versions: `org.freedesktop.portal.ScreenCast` 6,
`org.freedesktop.portal.RemoteDesktop` 2, available source types
monitor|window|virtual.

`examples/portal_spike.rs` implements the combined flow the design calls for:

1. `RemoteDesktop.create_session`
2. `RemoteDesktop.SelectDevices` (keyboard + pointer)
3. `ScreenCast.SelectSources` on the same session (monitor, single, cursor
   metadata, no persist)
4. `RemoteDesktop.Start`, which is the call that raises the consent dialog
5. `ScreenCast.OpenPipeWireRemote`, then a PipeWire stream on that fd
6. `NotifyPointerMotionAbsolute` through the same session

Observed: run from a shell that is not attached to the graphical session, the
`Start` call blocked and was denied by the 60 s timeout built into the example.
No dialog was answered, so no stream reached the PipeWire consumer. Two things
remain unproven and need a person at the screen:

- the number of dialogs the combined session raises (one is expected: device
  selection and screen selection in a single prompt),
- that frames arrive and `NotifyPointerMotionAbsolute` lands the host pointer.

The flow is implemented and compiles; task 1.4 stays open until it is run with
consent. Every agent restart re-raises the dialog, which matches design D5
(one portal session per process lifetime).
