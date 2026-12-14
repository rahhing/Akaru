use std::{
    collections::BTreeMap,
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use akaru_net::ScopedClient;
use parking_lot::Mutex;
use tokio::sync::oneshot;

use crate::{
    engine::{self, CallRequest, Mailbox, Message},
    error::{CallFailure, RuntimeError},
    host::{CallTrace, JsonOps, SharedStore},
    limits::Limits,
};

const REPLY_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct Script {
    pub name: String,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct IsolateSpec {
    pub extension_id: String,
    pub scripts: Vec<Script>,
    pub limits: Limits,
    pub pool_size: NonZeroUsize,
}

#[derive(Clone, Debug)]
pub struct HostServices {
    pub http: ScopedClient,
    pub store: SharedStore,
    pub preferences: Arc<BTreeMap<String, String>>,
    pub json_ops: JsonOps,
    pub runtime: tokio::runtime::Handle,
}

#[derive(Clone, Debug)]
pub struct CallOutput {
    pub result: Result<serde_json::Value, CallFailure>,
    pub trace: CallTrace,
    pub elapsed: Duration,
}

#[derive(Clone)]
struct Slot {
    mailbox: Mailbox,
    alive: Arc<AtomicBool>,
    in_flight: Arc<AtomicUsize>,
}

// Count queued and running requests, not the lifetime of the caller's future.
// The mailbox owns this guard even if the caller stops awaiting its reply.
pub(crate) struct InFlight(Arc<AtomicUsize>);

impl InFlight {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(count))
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Slot {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn load(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }
}

struct PoolShared {
    spec: Arc<IsolateSpec>,
    services: HostServices,
    slots: Mutex<Vec<Slot>>,
}

impl Drop for PoolShared {
    fn drop(&mut self) {
        for slot in self.slots.get_mut().iter() {
            let _thread_gone = slot.mailbox.send(Message::Shutdown);
        }
    }
}

#[derive(Clone)]
pub struct IsolatePool {
    shared: Arc<PoolShared>,
}

impl std::fmt::Debug for IsolatePool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IsolatePool")
            .field("extension", &self.shared.spec.extension_id)
            .finish_non_exhaustive()
    }
}

impl IsolatePool {
    pub async fn start(spec: IsolateSpec, services: HostServices) -> Result<Self, RuntimeError> {
        let spec = Arc::new(spec);
        let mut slots = Vec::with_capacity(spec.pool_size.get());

        for index in 0..spec.pool_size.get() {
            slots.push(spawn_slot(&spec, &services, index).await?);
        }

        Ok(Self {
            shared: Arc::new(PoolShared {
                spec,
                services,
                slots: Mutex::new(slots),
            }),
        })
    }

    pub fn extension_id(&self) -> &str {
        &self.shared.spec.extension_id
    }

    pub async fn call(
        &self,
        function: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<CallOutput, RuntimeError> {
        let mut last_error = RuntimeError::IsolateRecycled;

        for _attempt in 0..2 {
            let slot = self.acquire().await?;

            let (reply, answer) = oneshot::channel();
            let request = CallRequest {
                function: function.to_owned(),
                args: args.clone(),
                _in_flight: InFlight::new(&slot.in_flight),
                reply,
            };

            if slot.mailbox.send(Message::Call(request)).is_err() {
                slot.alive.store(false, Ordering::Release);
                last_error = RuntimeError::IsolateStopped;
                continue;
            }

            let budget = self.shared.spec.limits.call_deadline + REPLY_GRACE;
            let outcome = tokio::time::timeout(budget, answer).await;

            match outcome {
                Ok(Ok(Ok(output))) => return Ok(output),
                Ok(Ok(Err(RuntimeError::IsolateRecycled))) => {
                    last_error = RuntimeError::IsolateRecycled;
                }
                Ok(Ok(Err(error))) => return Err(error),
                Ok(Err(_)) => {
                    slot.alive.store(false, Ordering::Release);
                    last_error = RuntimeError::IsolateStopped;
                }
                Err(_) => {
                    slot.alive.store(false, Ordering::Release);
                    return Err(RuntimeError::Unresponsive {
                        function: function.to_owned(),
                        deadline: self.shared.spec.limits.call_deadline,
                    });
                }
            }
        }

        Err(last_error)
    }

    async fn acquire(&self) -> Result<Slot, RuntimeError> {
        let (best_alive, dead_index) = {
            let slots = self.shared.slots.lock();
            let best_alive = slots
                .iter()
                .filter(|slot| slot.is_alive())
                .min_by_key(|slot| slot.load())
                .cloned();
            let dead_index = slots.iter().position(|slot| !slot.is_alive());
            (best_alive, dead_index)
        };

        if let Some(slot) = &best_alive
            && slot.load() == 0
        {
            return Ok(slot.clone());
        }

        match (dead_index, best_alive) {
            (Some(index), _) => {
                let replacement =
                    spawn_slot(&self.shared.spec, &self.shared.services, index).await?;
                let mut slots = self.shared.slots.lock();

                if let Some(previous) = slots.get(index) {
                    let _thread_gone = previous.mailbox.send(Message::Shutdown);
                }
                if index < slots.len() {
                    slots[index] = replacement.clone();
                }
                Ok(replacement)
            }
            (None, Some(slot)) => Ok(slot),
            (None, None) => Err(RuntimeError::IsolateStopped),
        }
    }
}

async fn spawn_slot(
    spec: &Arc<IsolateSpec>,
    services: &HostServices,
    index: usize,
) -> Result<Slot, RuntimeError> {
    let alive = Arc::new(AtomicBool::new(true));
    let (ready, started) = oneshot::channel();

    let thread = engine::spawn(
        Arc::clone(spec),
        services.clone(),
        index,
        Arc::clone(&alive),
        ready,
    )?;

    started.await.map_err(|_| RuntimeError::IsolateStopped)??;

    Ok(Slot {
        mailbox: thread.mailbox,
        alive,
        in_flight: Arc::new(AtomicUsize::new(0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_call_stays_counted_only_until_mailbox_releases_it() {
        let count = Arc::new(AtomicUsize::new(0));
        let (mailbox, inbox) = std::sync::mpsc::channel();
        let (reply, answer) = oneshot::channel();
        let request = CallRequest {
            function: String::new(),
            args: Vec::new(),
            reply,
            _in_flight: InFlight::new(&count),
        };
        assert!(mailbox.send(Message::Call(request)).is_ok());
        drop(answer);
        assert_eq!(count.load(Ordering::Acquire), 1);
        drop(inbox);
        assert_eq!(count.load(Ordering::Acquire), 0);
    }
}
