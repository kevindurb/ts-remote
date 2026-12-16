# Spec Delta

## Purpose

Defines the experience in the remote browser: getting connected from nothing but a URL, staying connected through interruptions, and seeing enough to diagnose a bad stream.

## ADDED Requirements

### Requirement: A URL is the entire installation

The client SHALL run in a current desktop browser with no extension, plugin, download, or native component, and all assets MUST be served by the agent itself with no third-party network requests.

#### Scenario: First visit
- **WHEN** a peer opens the service URL in a current desktop browser
- **THEN** the session view loads from the agent alone and requests nothing from external origins

#### Scenario: Mobile browser
- **WHEN** the URL is opened in a mobile browser
- **THEN** the client states that mobile clients are unsupported in this version and does not start a broken session

### Requirement: Session state is always explained

The client SHALL show an explicit state for awaiting approval, approved and streaming, refused, busy, permission blocked, host locked, and disconnected, and MUST NOT present a blank or ambiguous screen in any of those states.

#### Scenario: Awaiting host approval
- **WHEN** the client has requested control and the host has not yet answered
- **THEN** the client displays that it is waiting and offers to cancel

#### Scenario: Host permission blocked
- **WHEN** the agent reports that a required permission is missing
- **THEN** the client names the missing permission instead of retrying indefinitely

### Requirement: Fullscreen and keyboard capture are requested on start

On approval the client SHALL request fullscreen and keyboard capture, and it MUST provide a visible and keyboard-accessible way to release both.

#### Scenario: Entering control
- **WHEN** the session is approved
- **THEN** the client requests fullscreen and keyboard capture and shows the exit control

#### Scenario: Releasing control
- **WHEN** the user presses the documented release key or clicks the exit control
- **THEN** fullscreen and keyboard capture are released and input to the host stops

### Requirement: Interrupted sessions reconnect

The client SHALL attempt to reconnect after a transport interruption with bounded backoff, and MUST resume the existing session when the host still holds it or clearly report that the session ended when it does not.

#### Scenario: Transient network loss
- **WHEN** the transport drops and returns within the reconnect window
- **THEN** the client reconnects and resumes streaming without a new approval

#### Scenario: Session ended on the host
- **WHEN** the host has ended the session during the disconnect
- **THEN** the client reports that the session ended and offers a fresh request

### Requirement: Diagnostics are available in-session

The client SHALL expose a diagnostics view reporting frame rate, bitrate, resolution, round-trip time, dropped frames, active codec, and whether the path is direct or relayed.

#### Scenario: Diagnosing a poor stream
- **WHEN** the user opens diagnostics during an active session
- **THEN** current transport and encoding figures are shown and continue updating

### Requirement: Quality presets are user-selectable

The client SHALL offer presets covering resolution, frame rate, and bitrate, SHALL apply them without reconnecting, and MUST remember the last choice for the next visit.

#### Scenario: Reducing quality
- **WHEN** the user selects a lower preset during a session
- **THEN** the stream continues at the new settings and the choice is shown as active
