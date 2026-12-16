# Spec Delta

## Purpose

Defines how a remote browser drives the host's keyboard and pointer, how coordinates and key codes map across layouts and scales, and where injection is structurally impossible.

## ADDED Requirements

### Requirement: Key codes are layout independent

The agent SHALL map browser key events to physical key positions on the host rather than to characters, so that the host's own keyboard layout decides which character is produced.

#### Scenario: Different layouts
- **WHEN** the client uses a different keyboard layout than the host
- **THEN** the host receives the key at the same physical position and produces the character its own layout assigns

#### Scenario: Non-US characters
- **WHEN** the client types a character that requires a host-side modifier or dead key
- **THEN** the produced text matches what the host layout would type locally

### Requirement: Shortcuts reach the host

The agent SHALL deliver modifier combinations used by the host operating system, including window switching, workspace switching, and system shortcuts, except combinations the browser reserves and cannot release.

#### Scenario: Host window switch
- **WHEN** the client sends the host platform's window-switching shortcut
- **THEN** the shortcut executes on the host and is not swallowed by the client

#### Scenario: Documented browser limits
- **WHEN** the client asks for a combination the browser reserves for itself
- **THEN** the client reports which combination cannot be forwarded rather than silently dropping it

### Requirement: No stuck keys

The agent SHALL release every key it pressed when a session ends, the client loses focus, or the transport closes.

#### Scenario: Abrupt disconnect
- **WHEN** a client disappears while modifiers are held
- **THEN** the agent releases the held keys so the host is not left in a modified state

### Requirement: Pointer supports absolute and relative motion

The agent SHALL support absolute pointer positioning for normal desktop use and relative motion for captured-pointer use, and MUST map client coordinates through the active display's geometry, scale, and any letterboxing.

#### Scenario: Absolute positioning
- **WHEN** the client moves the pointer to a position on the video surface
- **THEN** the host pointer lands at the corresponding position on the captured display

#### Scenario: Relative mode
- **WHEN** the client enters captured-pointer mode
- **THEN** motion deltas are applied on the host and the host pointer is not clamped by the client's viewport

### Requirement: The cursor is rendered by the client

The agent SHALL report cursor position and cursor image separately from the video stream, and the client SHALL draw the cursor locally rather than receiving it baked into captured frames.

#### Scenario: Cursor tracking
- **WHEN** the host pointer moves
- **THEN** the client updates the drawn cursor position without waiting for a new encoded frame

#### Scenario: Shape change
- **WHEN** the host cursor shape changes
- **THEN** the client draws the new shape for subsequent positions

### Requirement: Injection respects secure surfaces

The agent SHALL document and report that input cannot reach secure desktops, elevation prompts, login windows, or a locked session, and MUST NOT claim control it does not have.

#### Scenario: Elevation prompt appears
- **WHEN** an operating-system elevation prompt takes over the desktop
- **THEN** the agent reports that input and capture are suspended until the prompt is dismissed

### Requirement: Only the authorized session may inject

The agent SHALL accept input exclusively from the session it approved and MUST ignore input from any other connected client.

#### Scenario: Busy host receives input attempt
- **WHEN** a refused or non-approved client sends input events
- **THEN** the agent discards the events and leaves host input untouched
