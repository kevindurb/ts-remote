# Spec Delta

## Purpose

Defines what a viewer sees: which region of the desktop is captured, how it is encoded and delivered to a browser, and what latency and quality the system promises under good and poor network conditions.

## ADDED Requirements

### Requirement: One selectable capture source

The agent SHALL enumerate the available desktop capture sources, capture exactly one at a time, and permit switching the active source without restarting the agent or the browser session.

#### Scenario: Multiple displays
- **WHEN** the machine has more than one display
- **THEN** the setup page and the client list each display and capture only the selected one

#### Scenario: Source switch mid-session
- **WHEN** the user selects a different display during an active session
- **THEN** the stream continues from the new source and the client keeps its connection

### Requirement: Hardware encoding with a software fallback

The agent SHALL encode with a hardware H.264 encoder when one is available and MUST fall back to a software encoder otherwise. The agent MUST report which encoder is active. v1 SHALL encode 4:2:0 8-bit and MUST NOT expose HDR.

#### Scenario: Hardware encoder available
- **WHEN** a platform hardware encoder can be initialized for the selected source
- **THEN** frames are encoded in hardware and the active encoder name is reported

#### Scenario: Hardware encoder unavailable
- **WHEN** hardware encoding cannot be initialized
- **THEN** the agent selects software encoding, reports the fallback, and continues serving

### Requirement: Encoding is tuned for latency, not compression

The encoder SHALL be configured without B-frames, without lookahead, and with intra-refresh instead of periodic full keyframes in the steady state, so that no frame is delayed to improve compression.

#### Scenario: Frame is never held for lookahead
- **WHEN** a frame is captured
- **THEN** it is submitted to the encoder immediately and is not withheld to improve later compression

### Requirement: Frames are dropped rather than queued

When the encoder or the network cannot keep up, the agent SHALL drop or skip frames and MUST NOT accumulate a backlog that increases end-to-end delay.

#### Scenario: Slow consumer or congestion
- **WHEN** the transport cannot carry the produced frame rate
- **THEN** the agent reduces the frame rate and stale frames are discarded instead of buffered

### Requirement: Quality adapts to available capacity

The agent SHALL adapt resolution, frame rate, and bitrate to measured transport capacity, reducing quality when delay or loss grows and restoring it when capacity returns.

#### Scenario: Capacity drops
- **WHEN** measured capacity falls below the configured target
- **THEN** the agent lowers frame rate and bitrate before degrading resolution

#### Scenario: Capacity recovers
- **WHEN** measured capacity stays above the current target
- **THEN** the agent raises quality back toward the configured preset

### Requirement: The client renders without plugins

The stream SHALL be delivered as a standard WebRTC video track and displayed by the browser using native media capabilities, with the first frame visible within the connection timeout and no browser extension or codec installation required.

#### Scenario: First frame
- **WHEN** a peer is approved and the transport is established
- **THEN** the first frame is displayed within the documented connection timeout

#### Scenario: Unsupported encoder on the client
- **WHEN** the browser cannot decode the selected encoding
- **THEN** the agent negotiates a supported encoding or reports that no compatible encoding exists

### Requirement: Capture survives display changes

The agent SHALL reinitialize capture when the display configuration changes, the session is locked, or the capture pipeline errors, and MUST resume streaming without restarting the process.

#### Scenario: Resolution change
- **WHEN** the display resolution or scale changes during a session
- **THEN** capture is reinitialized at the new geometry and the stream resumes

#### Scenario: Session locked
- **WHEN** the user locks the desktop
- **THEN** the agent stops delivering frames, reports the reason, and resumes when the session is unlocked
