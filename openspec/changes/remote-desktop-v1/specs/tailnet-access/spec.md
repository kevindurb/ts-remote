# Spec Delta

## Purpose

Defines how a browser session is authorized and addressed: identity comes from the tailnet, never from the application, and the host decides who may control its screen.

## ADDED Requirements

### Requirement: Tailnet identity is the only credential

The agent SHALL authorize every connection using the peer identity reported by the system `tailscaled`, and SHALL NOT implement accounts, passwords, tokens, pairing codes, or per-user secrets. When peer identity cannot be resolved, the agent MUST deny the connection.

#### Scenario: Allowlisted peer is accepted
- **WHEN** a peer whose login or tag appears in the agent's allowlist opens the service URL
- **THEN** the agent admits the peer to the session request flow

#### Scenario: Peer outside the allowlist is refused
- **WHEN** a peer resolves to a login or tag that is not allowlisted
- **THEN** the agent refuses the connection and returns a message naming the peer identity and the reason

#### Scenario: Identity cannot be resolved
- **WHEN** the agent cannot obtain peer identity from `tailscaled`
- **THEN** no session is created and the client is told that authorization is unavailable

### Requirement: The service address is published without user action

On startup the agent SHALL register HTTPS serving for its local port through the system `tailscaled` and SHALL present the resulting URL to the user. When the registration is rejected for lack of LocalAPI permission, the agent MUST keep serving locally, MUST display the exact remediation command, and MUST NOT fail silently.

#### Scenario: Serve registration succeeds
- **WHEN** the agent starts and holds sufficient LocalAPI permission
- **THEN** it registers its own serving config and shows the reachable `https://` URL

#### Scenario: Operator permission is missing
- **WHEN** registration is rejected because the user is not the Tailscale operator
- **THEN** the agent displays the one-time `tailscale set --operator` command and continues serving on a local address

### Requirement: Exposure is limited to the tailnet

The agent SHALL accept connections only from tailnet peers and MUST NOT enable Tailscale Funnel or any public exposure.

#### Scenario: Public access is never configured
- **WHEN** the agent publishes its address
- **THEN** no Funnel configuration is created and the listening socket is not bound to a public interface

### Requirement: One control session at a time with host consent

The agent SHALL permit at most one controlling session. A session MUST begin only after explicit host approval, unless the agent is configured to approve a specific peer automatically. A new peer arriving while a session is active MUST be refused with a busy status rather than queued.

#### Scenario: First connection requires approval
- **WHEN** an allowlisted peer requests control and auto-approval is not configured
- **THEN** the host is prompted to approve or deny, and the session starts only on approval

#### Scenario: Second peer is refused
- **WHEN** a peer requests control while another session is active
- **THEN** the request is refused as busy and the active session is unaffected

#### Scenario: Approval times out
- **WHEN** the host does not answer an approval request within the configured window
- **THEN** the request is denied and the peer is disconnected

### Requirement: Transport path is reported

The agent SHALL report whether the session is travelling over a direct path or a relay, and the client SHALL be able to display that state alongside its diagnostics.

#### Scenario: Relayed session is identifiable
- **WHEN** the session is carried by a relay rather than a direct path
- **THEN** the reported path state reads as relayed and the client displays it
