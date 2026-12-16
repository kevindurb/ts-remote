//! One controller at a time, with a short window to resume.
//!
//! A session starts as pending and becomes active only when the host approves
//! it, or immediately for an auto-approved peer. A request that arrives while
//! another controller holds the machine is refused as busy rather than queued.
//! When an active transport drops, the controller is detached for a grace
//! window so the same approved peer can reconnect without a new approval.

use std::time::{Duration, Instant};

use rand::RngExt;

use crate::tailscale::Identity;

/// Where a controller request is in its approval lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the host to approve or deny.
    Pending,
    /// Approved and allowed to control the host.
    Active,
}

/// The controller slot.
#[derive(Debug, Clone)]
pub struct Controller {
    pub id: u64,
    pub peer: Identity,
    pub phase: Phase,
    pub requested_at: Instant,
    pub deadline: Option<Instant>,
    /// Secret the client presents to resume after a transport drop.
    pub token: String,
    /// Set while the transport is gone and the session waits for a reconnect.
    pub detached_until: Option<Instant>,
}

/// The answer to a control request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The request is waiting for the host.
    Pending { id: u64, deadline: Instant },
    /// The request is approved now.
    Approved { id: u64, token: String },
    /// Another controller already holds the machine.
    Busy { peer: String },
}

/// The controller registry. Cheap to lock for the duration of one call.
#[derive(Debug, Default)]
pub struct Sessions {
    next_id: u64,
    controller: Option<Controller>,
}

impl Sessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask for control. `auto` approves without a prompt.
    pub fn request(
        &mut self,
        peer: &Identity,
        auto: bool,
        timeout: Duration,
        now: Instant,
    ) -> Request {
        if let Some(current) = &self.controller {
            return Request::Busy {
                peer: current.peer.label(),
            };
        }

        self.next_id += 1;
        let id = self.next_id;
        let token = new_token();
        let (phase, deadline) = if auto {
            (Phase::Active, None)
        } else {
            (Phase::Pending, Some(now + timeout))
        };
        self.controller = Some(Controller {
            id,
            peer: peer.clone(),
            phase,
            requested_at: now,
            deadline,
            token: token.clone(),
            detached_until: None,
        });

        match phase {
            Phase::Active => Request::Approved { id, token },
            Phase::Pending => Request::Pending {
                id,
                deadline: deadline.expect("pending requests have a deadline"),
            },
        }
    }

    /// Resume a session with the token issued at approval. The peer must still
    /// match the approved identity.
    pub fn resume(&mut self, token: &str, peer: &Identity) -> Option<u64> {
        let controller = self.controller.as_mut()?;
        if controller.phase != Phase::Active
            || controller.token != token
            || controller.peer.login != peer.login
        {
            return None;
        }
        controller.detached_until = None;
        Some(controller.id)
    }

    /// The current controller, pending or active.
    pub fn controller(&self) -> Option<&Controller> {
        self.controller.as_ref()
    }

    /// Approve a pending request.
    pub fn approve(&mut self, id: u64) -> bool {
        match &mut self.controller {
            Some(controller) if controller.id == id && controller.phase == Phase::Pending => {
                controller.phase = Phase::Active;
                controller.deadline = None;
                true
            }
            _ => false,
        }
    }

    /// Deny a pending request.
    pub fn deny(&mut self, id: u64) -> bool {
        match &self.controller {
            Some(controller) if controller.id == id && controller.phase == Phase::Pending => {
                self.controller = None;
                true
            }
            _ => false,
        }
    }

    /// Mark an active session as detached, keeping it for `grace`.
    pub fn detach(&mut self, id: u64, grace: Duration, now: Instant) -> bool {
        match &mut self.controller {
            Some(controller) if controller.id == id && controller.phase == Phase::Active => {
                controller.detached_until = Some(now + grace);
                true
            }
            _ => false,
        }
    }

    /// Clear a pending request or a detached session whose window has passed.
    pub fn expire(&mut self, now: Instant) -> bool {
        let expired = match &self.controller {
            Some(controller) if controller.phase == Phase::Pending => {
                controller.deadline.is_some_and(|deadline| now >= deadline)
            }
            Some(controller) => controller.detached_until.is_some_and(|until| now >= until),
            None => false,
        };
        if expired {
            self.controller = None;
        }
        expired
    }

    /// End a controller's session, freeing the slot.
    pub fn finish(&mut self, id: u64) -> bool {
        match &self.controller {
            Some(controller) if controller.id == id => {
                self.controller = None;
                true
            }
            _ => false,
        }
    }

    /// Whether this id may inject input right now.
    pub fn is_active(&self, id: u64) -> bool {
        self.controller.as_ref().is_some_and(|controller| {
            controller.id == id
                && controller.phase == Phase::Active
                && controller.detached_until.is_none()
        })
    }
}

fn new_token() -> String {
    format!("{:032x}", rand::rng().random::<u128>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(login: &str, node: &str) -> Identity {
        Identity {
            login: Some(login.into()),
            display: None,
            node: node.into(),
            dns_name: format!("{node}.example.ts.net"),
            tags: Vec::new(),
        }
    }

    #[test]
    fn first_request_waits_for_approval() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let request = sessions.request(&peer("a@example", "a"), false, Duration::from_secs(60), now);
        let Request::Pending { id, .. } = request else {
            panic!("expected a pending request");
        };
        assert_eq!(sessions.controller().unwrap().phase, Phase::Pending);
        assert!(sessions.approve(id));
        assert!(sessions.is_active(id));
    }

    #[test]
    fn second_peer_is_busy() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let _ = sessions.request(&peer("a@example", "a"), false, Duration::from_secs(60), now);
        let request = sessions.request(&peer("b@example", "b"), false, Duration::from_secs(60), now);
        assert_eq!(
            request,
            Request::Busy {
                peer: "a@example (a)".into()
            }
        );
        assert_eq!(sessions.controller().unwrap().peer.node, "a");
    }

    #[test]
    fn unanswered_request_expires() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let request = sessions.request(&peer("a@example", "a"), false, Duration::from_secs(5), now);
        assert!(matches!(request, Request::Pending { .. }));
        assert!(!sessions.expire(now + Duration::from_secs(4)));
        assert!(sessions.expire(now + Duration::from_secs(5)));
        assert!(sessions.controller().is_none());
    }

    #[test]
    fn auto_approved_peer_is_immediately_active() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let request = sessions.request(&peer("a@example", "a"), true, Duration::from_secs(60), now);
        let Request::Approved { id, .. } = request else {
            panic!("expected an approval");
        };
        assert!(sessions.is_active(id));
        assert!(sessions.finish(id));
        assert!(!sessions.is_active(id));
    }

    #[test]
    fn denying_mid_session_does_not_drop_the_active_controller() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let request = sessions.request(&peer("a@example", "a"), true, Duration::from_secs(60), now);
        let Request::Approved { id, .. } = request else {
            panic!("expected an approval");
        };
        assert!(!sessions.deny(id));
        assert!(sessions.is_active(id));
    }

    #[test]
    fn detached_session_resumes_with_its_token_only() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let Request::Approved { id, token } =
            sessions.request(&peer("a@example", "a"), true, Duration::from_secs(60), now)
        else {
            panic!("expected an approval");
        };

        assert!(sessions.detach(id, Duration::from_secs(15), now));
        assert!(!sessions.is_active(id), "detached sessions cannot inject");

        assert_eq!(
            sessions.resume("not-the-token", &peer("a@example", "a")),
            None
        );
        assert_eq!(
            sessions.resume(&token, &peer("b@example", "b")),
            None,
            "another peer cannot take the session"
        );
        assert_eq!(sessions.resume(&token, &peer("a@example", "a")), Some(id));
        assert!(sessions.is_active(id));
    }

    #[test]
    fn detached_session_expires() {
        let now = Instant::now();
        let mut sessions = Sessions::new();
        let Request::Approved { id, .. } =
            sessions.request(&peer("a@example", "a"), true, Duration::from_secs(60), now)
        else {
            panic!("expected an approval");
        };
        assert!(sessions.detach(id, Duration::from_secs(5), now));
        assert!(!sessions.expire(now + Duration::from_secs(4)));
        assert!(sessions.expire(now + Duration::from_secs(5)));
        assert!(sessions.controller().is_none());
    }
}
