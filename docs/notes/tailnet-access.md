# Tailnet access: LocalAPI findings

Observed on Tailscale 1.104.5, Linux, Fedora Kinoite 44.

## Identity

- `GET /localapi/v0/whois?addr=<ip>:<port>` matches by IP and ignores the port.
- `whois` returns the FQDN as `Node.Name` (with a trailing dot). `DNSName` is
  what the `status` document uses; a parser that only reads `DNSName` from a
  `whois` response gets an empty name and cannot match peers. Both fields are
  read, preferring `Name`.
- Tagged nodes have `UserProfile.LoginName = "tagged-devices"` plus `Tags`.
  They must not count as "user devices"; the default allowlist admits user
  devices only, and a tag entry admits the tagged node explicitly.
- An address that `tailscaled` does not know returns HTTP 404
  `no match for IP:port`. The agent turns that into "authorization
  unavailable" and does not create a session.

## Serve

- `POST /localapi/v0/serve-config` with the JSON document replaces the config.
  The agent reads it, merges its own `TCP."443"` and
  `Web."<node>:443".Handlers."/"` entries, and posts the result. Keys are
  `dev.beaver-cloud.ts.net:443` (no trailing dot).
- Without `tailscale set --operator=$USER` the write fails with HTTP 403
  `serve config denied`. Reads still work, so the agent can report the exact
  remediation command and keep serving on the tailnet address.
- Requests proxied by serve arrive from `127.0.0.1` with:
  - `Tailscale-User-Login`, `Tailscale-User-Name`, `Tailscale-User-Profile-Pic`
  - `X-Forwarded-For` carrying the peer's tailnet IP
  - `X-Forwarded-Host`, `X-Forwarded-Proto`

  The agent trusts these only on a loopback connection, uses the login for
  authorization, and resolves `X-Forwarded-For` through `whois` to report the
  transport path for the right node. Host-only endpoints (`approve`, `deny`,
  `quit`) reject requests that carry serve identity headers, so a remote peer
  proxied through serve cannot approve itself.

## Media

- `str0m` correlates an incoming datagram with a local candidate using the
  `destination` passed in `Receive`. The media socket is therefore bound to
  the exact advertised address (loopback for host sessions, the tailnet IP for
  peers) and that bound address is reported as the destination. Binding
  `0.0.0.0` and reporting it breaks ICE: checks arrive but nothing is answered.
- Chrome's offer may start without candidates and trickle them afterwards, so
  the client sends `{"type":"candidate"}` messages over `/ws` and the session
  feeds them to `Rtc::add_remote_candidate`.

## Verification status

- Serve registration, the denied path, busy refusal, approval, denial,
  timeout, allowlist refusal and both client transports were exercised
  against this tailnet.
- Forcing a relayed (DERP) path needs a second node with its direct path
  blocked, which this host cannot arrange, so the relayed branch is covered by
  unit tests and the live direct case only.
