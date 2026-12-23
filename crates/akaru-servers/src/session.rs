use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub use akaru_secrets::SecretId as TokenRef;
use akaru_types::ServerId;
use parking_lot::{Mutex, RwLock};
use tokio::{
    task::JoinHandle,
    time::{Instant, sleep},
};
use url::Url;

use crate::{Health, ServerError, ServerFeature, ServerResult, Source};

struct SessionState {
    health: Health,
    relay_reprobe_at: Option<Instant>,
    events: Option<JoinHandle<ServerResult<()>>>,
    retired: bool,
}

pub struct ServerSession {
    pub id: ServerId,
    pub source: Arc<dyn Source>,
    pub token: TokenRef,
    state: Mutex<SessionState>,
}

impl ServerSession {
    pub fn new(id: ServerId, source: Arc<dyn Source>, token: TokenRef) -> Self {
        Self {
            id,
            source,
            token,
            state: Mutex::new(SessionState {
                health: Health::Connecting,
                relay_reprobe_at: None,
                events: None,
                retired: false,
            }),
        }
    }

    pub fn endpoint(&self) -> Option<Url> {
        self.source.endpoint()
    }

    pub fn supports(&self, feature: ServerFeature) -> bool {
        self.source.profile().supports(feature)
    }

    pub fn health(&self) -> Health {
        self.state.lock().health
    }

    pub async fn refresh_health(&self) -> Health {
        if let Some(health) = self.source.check_health().await {
            self.set_health(health);
        }

        self.health()
    }

    pub fn set_health(&self, health: Health) {
        let mut state = self.state.lock();

        if !state.retired {
            state.health = health;
        }
    }

    pub fn schedule_reprobe(&self, after: Duration) {
        let mut state = self.state.lock();

        if !state.retired {
            state.relay_reprobe_at = Some(Instant::now() + after);
        }
    }

    pub fn take_due_reprobe(&self, now: Instant) -> bool {
        let mut state = self.state.lock();

        if state.relay_reprobe_at.is_some_and(|when| when <= now) {
            state.relay_reprobe_at.take();
            return true;
        }

        false
    }

    pub fn start_library_events(&self) -> bool {
        let mut state = self.state.lock();

        if state.retired
            || self.source.library_events().is_none()
            || state
                .events
                .as_ref()
                .is_some_and(|task| !task.is_finished())
        {
            return false;
        }

        let source = self.source.clone();

        state.events = Some(tokio::spawn(async move {
            let Some(events) = source.library_events() else {
                return Ok(());
            };
            let mut backoff = Duration::from_secs(1);

            loop {
                let started = Instant::now();

                if let Err(error @ ServerError::Status { code: 401 | 403 }) = events.listen().await
                {
                    return Err(error);
                }

                if started.elapsed() > Duration::from_secs(60) {
                    backoff = Duration::from_secs(1);
                }

                sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }));

        true
    }

    pub async fn stop_library_events(&self) {
        let task = self.state.lock().events.take();

        if let Some(task) = task {
            task.abort();

            let _ = task.await;
        }
    }

    fn retire(&self) {
        let mut state = self.state.lock();

        state.retired = true;
        state.health = Health::Offline;
        state.relay_reprobe_at = None;

        if let Some(task) = state.events.take() {
            task.abort();
        }
    }
}

impl Drop for ServerSession {
    fn drop(&mut self) {
        if let Some(task) = self.state.get_mut().events.take() {
            task.abort();
        }
    }
}

#[derive(Default)]
pub struct ServerRegistry(RwLock<BTreeMap<ServerId, Arc<ServerSession>>>);

impl ServerRegistry {
    pub fn insert(&self, session: ServerSession) -> Option<Arc<ServerSession>> {
        let previous = self.0.write().insert(session.id.clone(), Arc::new(session));

        if let Some(session) = &previous {
            session.retire();
        }

        previous
    }

    pub fn get(&self, id: &ServerId) -> Option<Arc<ServerSession>> {
        self.0.read().get(id).cloned()
    }

    pub fn remove(&self, id: &ServerId) -> Option<Arc<ServerSession>> {
        let removed = self.0.write().remove(id);

        if let Some(session) = &removed {
            session.retire();
        }

        removed
    }

    pub fn sessions(&self) -> Vec<Arc<ServerSession>> {
        self.0.read().values().cloned().collect()
    }
}

impl Drop for ServerRegistry {
    fn drop(&mut self) {
        for session in self.0.get_mut().values() {
            session.retire();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use akaru_types::{ServerBackend, ServerId};
    use tokio::time::Instant;

    use super::{ServerRegistry, ServerSession, TokenRef};
    use crate::{Health, ServerProfile, Source};

    struct TestSource(ServerProfile);

    impl Source for TestSource {
        fn profile(&self) -> &ServerProfile {
            &self.0
        }
    }

    #[test]
    fn registry_replacement_retires_old_session_and_cancels_pending_reprobe() {
        let server = ServerId::new("fixture");
        let profile = ServerProfile::new(ServerBackend::Plex, None);
        let source = Arc::new(TestSource(profile));
        let registry = ServerRegistry::default();

        assert!(registry.get(&server).is_none());
        assert!(
            registry
                .insert(ServerSession::new(
                    server.clone(),
                    source.clone(),
                    TokenRef::new("fixture-token-ref-a").unwrap()
                ))
                .is_none()
        );

        let first = registry.get(&server).unwrap();

        first.set_health(Health::Online);
        first.schedule_reprobe(Duration::ZERO);

        let previous = registry
            .insert(ServerSession::new(
                server.clone(),
                source,
                TokenRef::new("fixture-token-ref-b").unwrap(),
            ))
            .unwrap();

        assert!(Arc::ptr_eq(&previous, &first));

        first.set_health(Health::Online);

        assert_eq!(first.health(), Health::Offline);
        assert!(!first.take_due_reprobe(Instant::now()));

        let current = registry.remove(&server).unwrap();

        assert_eq!(current.token.as_str(), "fixture-token-ref-b");
        assert_eq!(current.health(), Health::Offline);
        assert!(registry.sessions().is_empty());
    }
}
