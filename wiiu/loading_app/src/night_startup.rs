//! Ownership and cancellation for one ordinary remote startup.
use std::sync::Mutex;

use horizon_wiiu_mcp::oauth::{self, Principal};
use serde_json::{json, Value};

use super::launch_authorized;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Queued,
    Loading,
    Draining,
    Handoff,
    Cancelled,
    Failed,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Loading => "loading",
            Self::Draining => "draining",
            Self::Handoff => "handoff_started",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    fn cancellable(self) -> bool {
        matches!(self, Self::Queued | Self::Loading)
    }
}

struct State {
    phase: Phase,
    cancel: Option<Principal>,
}

impl State {
    fn poll_cancel(&mut self) -> bool {
        if self.phase.cancellable()
            && self
                .cancel
                .take()
                .is_some_and(|principal| launch_authorized(&principal))
        {
            self.phase = Phase::Draining;
        }
        self.phase == Phase::Draining
    }
}

pub(crate) struct Startup {
    pub(super) id: String,
    pub(super) owner: String,
    state: Mutex<State>,
}

impl Startup {
    pub(super) fn new(owner: &Principal) -> Result<Self, oauth::Error> {
        let id = u128::from_be_bytes(oauth::random_bytes()?);
        Ok(Self {
            id: format!("{id:032x}"),
            owner: owner.client_id.clone(),
            state: Mutex::new(State {
                phase: Phase::Queued,
                cancel: None,
            }),
        })
    }

    pub(super) fn status(&self) -> Value {
        let state = self.state.lock().unwrap();
        json!({
            "launch_id": self.id,
            "phase": state.phase.name(),
            "cancel_requested": state.cancel.is_some() || state.phase == Phase::Draining,
        })
    }

    pub(super) fn request_cancel(&self, principal: &Principal) -> bool {
        let mut state = self.state.lock().unwrap();
        if self.owner != principal.client_id
            || !launch_authorized(principal)
            || !state.phase.cancellable()
        {
            return false;
        }
        state.cancel = Some(principal.clone());
        true
    }

    pub(super) fn begin_loading(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.phase != Phase::Queued || state.poll_cancel() {
            return false;
        }
        state.phase = Phase::Loading;
        true
    }

    pub(crate) fn poll_cancel(&self) -> bool {
        self.state.lock().unwrap().poll_cancel()
    }

    /// Cancel and handoff compete under the same lock. The winner determines
    /// whether the foreground returns to Night or starts the pending game.
    pub(crate) fn begin_handoff(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.phase != Phase::Loading || state.poll_cancel() {
            return false;
        }
        state.phase = Phase::Handoff;
        true
    }

    pub(crate) fn finish(&self, returned: bool) {
        let mut state = self.state.lock().unwrap();
        if !returned {
            state.phase = Phase::Failed;
        } else if matches!(
            state.phase,
            Phase::Queued | Phase::Loading | Phase::Draining
        ) {
            state.phase = Phase::Cancelled;
        }
        state.cancel = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_wiiu_mcp::{
        oauth::{AuthorizeRequest, OAuth, Persistence, Tokens},
        service::Policy,
    };
    use std::{io, sync::mpsc, time::SystemTime};

    #[derive(Default)]
    struct Memory(Option<zeroize::Zeroizing<Vec<u8>>>);

    impl Persistence for Memory {
        fn load(&self) -> io::Result<Option<zeroize::Zeroizing<Vec<u8>>>> {
            Ok(self.0.clone())
        }

        fn save(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.0 = Some(zeroize::Zeroizing::new(bytes.to_vec()));
            Ok(())
        }
    }

    fn pair(oauth: &mut OAuth<Memory>, now: u64, label: &str) -> (Principal, Tokens) {
        let redirect = "http://127.0.0.1:55171/oauth/callback";
        oauth.open_pairing(now);
        let client = oauth
            .register(now, label, &[redirect.into()], true)
            .unwrap();
        let request = oauth
            .authorization(
                now,
                AuthorizeRequest {
                    client_id: &client,
                    redirect_uri: redirect,
                    scope: Some("launcher.read launcher.manage game.control"),
                    challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
                    state: "fixture",
                    resource: None,
                },
            )
            .unwrap();
        let approval = oauth.begin_consent(now, request).unwrap();
        oauth.decide(now, &approval, true).unwrap();
        let url = oauth
            .finish(now, &approval, "https://horizon.test")
            .unwrap()
            .unwrap();
        let code = url.query_pairs().find(|(key, _)| key == "code").unwrap().1;
        let tokens = oauth
            .exchange(
                now,
                &client,
                redirect,
                &code,
                "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
                None,
            )
            .unwrap();
        (
            oauth.authenticate(now, &tokens.access_token).unwrap(),
            tokens,
        )
    }

    #[test]
    fn authorized_cancel_and_game_handoff_have_one_winner() {
        super::super::load_policy(Policy {
            enabled: true,
            allow_game: true,
            allow_launch: true,
            no_ai: false,
        });
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut auth = OAuth::open(Memory::default(), "https://horizon.test/mcp".into()).unwrap();
        let (owner, tokens) = pair(&mut auth, now, "Launch owner");
        let (other, _) = pair(&mut auth, now, "Another client");
        let refreshed = auth
            .refresh(
                now,
                &owner.client_id,
                tokens.refresh_token.as_deref().unwrap(),
                None,
                None,
            )
            .unwrap();
        let caller = auth.authenticate(now, &refreshed.access_token).unwrap();

        let cancelled = Startup::new(&owner).unwrap();
        assert!(cancelled.begin_loading());
        assert!(!cancelled.request_cancel(&other));
        std::thread::scope(|scope| {
            let (allow_handoff, wait) = mpsc::channel();
            let startup = &cancelled;
            let foreground = scope.spawn(move || {
                wait.recv().unwrap();
                startup.begin_handoff()
            });
            assert!(cancelled.request_cancel(&caller));
            allow_handoff.send(()).unwrap();
            assert!(!foreground.join().unwrap());
        });
        assert_eq!(cancelled.status()["phase"], "draining");
        cancelled.finish(true);
        assert_eq!(cancelled.status()["phase"], "cancelled");

        let handed_off = Startup::new(&owner).unwrap();
        assert_ne!(handed_off.id, cancelled.id);
        assert!(handed_off.begin_loading());
        std::thread::scope(|scope| {
            let (sealed, wait) = mpsc::channel();
            let startup = &handed_off;
            let foreground = scope.spawn(move || {
                let allowed = startup.begin_handoff();
                sealed.send(allowed).unwrap();
            });
            assert!(wait.recv().unwrap());
            assert!(!handed_off.request_cancel(&caller));
            foreground.join().unwrap();
        });
        assert!(!handed_off.poll_cancel());
        assert_eq!(handed_off.status()["phase"], "handoff_started");
        handed_off.finish(false);
        assert_eq!(handed_off.status()["phase"], "failed");

        let revoked = Startup::new(&owner).unwrap();
        assert!(revoked.begin_loading());
        assert!(revoked.request_cancel(&caller));
        auth.revoke_client(&owner.client_id).unwrap();
        assert!(revoked.begin_handoff());
        assert!(!revoked.poll_cancel());
        super::super::load_policy(Policy::default());
    }
}
