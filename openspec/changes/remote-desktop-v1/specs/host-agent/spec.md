# Spec Delta

## Purpose

Defines the lifecycle of the host application on a person's own machine: how it is set up, what it demands of the operating system, how it stays running, and how the user observes and controls it.

## ADDED Requirements

### Requirement: Onboarding is a local web page

The agent SHALL present setup and status through a locally served web page and SHALL NOT require a native GUI toolkit. Opening the page MUST be the only setup action needed after installation.

#### Scenario: First launch opens setup
- **WHEN** the agent starts with no prior state
- **THEN** it opens the local setup page in the default browser and lists the remaining setup steps

### Requirement: Permissions are detected, explained, and gated

The agent SHALL detect the platform permissions it needs, report each as granted or missing on the setup page, and refuse to start a session while a required permission is missing. Missing permissions MUST be explained in terms of the operating system prompts the user will see.

#### Scenario: Capture permission missing
- **WHEN** screen recording permission has not been granted
- **THEN** the setup page marks capture as blocked, explains where to grant it, and no session can be started

#### Scenario: Permissions become available
- **WHEN** the user grants the missing permission and the agent re-checks
- **THEN** the setup page reports the agent as ready without requiring reinstalling

### Requirement: The agent runs inside the user's desktop session

The agent SHALL run as an unprivileged process in the logged-in user session and MUST NOT install a system service, daemon, driver, or require administrator rights.

#### Scenario: Start at login
- **WHEN** the user logs into their desktop
- **THEN** the agent starts automatically within that session and no elevation prompt is shown

#### Scenario: No desktop session
- **WHEN** the agent is started while no desktop session exists
- **THEN** it reports that capture is impossible until a user logs in and does not crash

### Requirement: Status page exposes address and control

The status page SHALL show the reachable URL with a scannable QR code, current permission state, active session state, a version string, and a control to quit the agent.

#### Scenario: User shares access
- **WHEN** the user opens the status page on a ready agent
- **THEN** the page displays the URL and QR code for another device to scan

#### Scenario: User stops the agent
- **WHEN** the user chooses quit on the status page
- **THEN** any active session ends and the process exits

### Requirement: A single instance owns the machine

The agent SHALL prevent a second instance from running concurrently, and a second launch MUST surface the existing instance rather than starting a competing listener.

#### Scenario: Second launch
- **WHEN** the installed application is launched while an instance is already running
- **THEN** the existing instance's status page is opened and no second listener is created

### Requirement: Configuration is optional

The agent SHALL operate with no configuration file. When a configuration file is present it MAY set the peer allowlist, capture source, quality defaults, auto-approval, and autostart, and an invalid file MUST be reported rather than silently ignored.

#### Scenario: No configuration file
- **WHEN** the agent starts without a configuration file
- **THEN** it starts with documented defaults and remains fully usable

#### Scenario: Invalid configuration
- **WHEN** the configuration file cannot be parsed or contains an unknown key
- **THEN** the agent reports the offending file and key and refuses to start
