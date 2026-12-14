use std::{
    collections::VecDeque,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use akaru_net::{FetchError, FetchResponse};
use boa_engine::{
    Context, JsError, JsString, JsValue, Source, builtins::promise::PromiseState,
    object::builtins::JsPromise,
};
use tokio::sync::oneshot;

use crate::{
    error::{CallFailure, RuntimeError},
    executor::HostExecutor,
    host::{self, HostState},
    pool::{CallOutput, HostServices, InFlight, IsolateSpec},
};

const WEB_PRELUDE: &str = include_str!("prelude/web.js");

pub(crate) type Mailbox = mpsc::Sender<Message>;

pub(crate) enum Message {
    Call(CallRequest),
    Completion(Completion),
    Shutdown,
}

pub(crate) struct CallRequest {
    pub(crate) _in_flight: InFlight,
    pub(crate) function: String,
    pub(crate) args: Vec<serde_json::Value>,
    pub(crate) reply: oneshot::Sender<Result<CallOutput, RuntimeError>>,
}

pub(crate) struct Completion {
    pub(crate) op: u64,
    pub(crate) outcome: OpOutcome,
}

pub(crate) enum OpOutcome {
    Fetch(Box<Result<FetchResponse, FetchError>>),
}

pub(crate) struct IsolateThread {
    pub(crate) mailbox: Mailbox,
}

pub(crate) fn spawn(
    spec: Arc<IsolateSpec>,
    services: HostServices,
    index: usize,
    alive: Arc<AtomicBool>,
    ready: oneshot::Sender<Result<(), RuntimeError>>,
) -> Result<IsolateThread, RuntimeError> {
    let (mailbox, inbox) = mpsc::channel();
    let own_mailbox = mailbox.clone();
    let thread_name = format!("akaru-ext-{}-{index}", spec.extension_id);

    thread::Builder::new()
        .name(thread_name)
        .stack_size(spec.limits.thread_stack_bytes)
        .spawn(
            move || match Isolate::new(&spec, services, own_mailbox, inbox) {
                Ok(mut isolate) => {
                    let _caller_gone = ready.send(Ok(()));

                    isolate.serve(&alive);
                }
                Err(error) => {
                    alive.store(false, Ordering::Release);

                    let _caller_gone = ready.send(Err(error));
                }
            },
        )
        .map_err(RuntimeError::ThreadSpawn)?;

    Ok(IsolateThread { mailbox })
}

struct Isolate {
    context: Context,
    executor: Rc<HostExecutor>,
    state: Rc<HostState>,
    inbox: Receiver<Message>,
    backlog: VecDeque<CallRequest>,
    spec: Arc<IsolateSpec>,
    shutting_down: bool,
}

impl Isolate {
    fn new(
        spec: &Arc<IsolateSpec>,
        services: HostServices,
        mailbox: Mailbox,
        inbox: Receiver<Message>,
    ) -> Result<Self, RuntimeError> {
        let executor = Rc::new(HostExecutor::default());
        let mut context = Context::builder()
            .job_executor(Rc::clone(&executor))
            .build()
            .map_err(|error| RuntimeError::EngineSetup {
                message: error.to_string(),
            })?;

        let limits = context.runtime_limits_mut();

        limits.set_loop_iteration_limit(spec.limits.loop_iteration_limit);
        limits.set_recursion_limit(spec.limits.recursion_limit);

        let state = HostState::new(
            spec.extension_id.clone(),
            services,
            spec.limits.clone(),
            mailbox,
        );

        host::install(Rc::clone(&state), &mut context).map_err(|error| {
            RuntimeError::EngineSetup {
                message: error.to_string(),
            }
        })?;

        let mut isolate = Self {
            context,
            executor,
            state,
            inbox,
            backlog: VecDeque::new(),
            spec: Arc::clone(spec),
            shutting_down: false,
        };

        isolate.evaluate_script("akaru:web", WEB_PRELUDE)?;
        for script in &spec.scripts {
            isolate.evaluate_script(&script.name, &script.source)?;
        }
        Ok(isolate)
    }

    fn evaluate_script(&mut self, name: &str, source: &str) -> Result<(), RuntimeError> {
        let deadline = Instant::now() + self.spec.limits.call_deadline;

        self.state.begin_call(deadline);

        let outcome = self
            .context
            .eval(Source::from_bytes(source))
            .and_then(|value| {
                self.context.run_jobs()?;
                Ok(value)
            });

        let _init_trace = self.state.end_call(&mut self.context);

        self.executor.clear();

        outcome
            .map(|_| ())
            .map_err(|error| RuntimeError::ScriptEvaluation {
                script: name.to_owned(),
                message: describe_error(error, &mut self.context),
            })
    }

    fn serve(&mut self, alive: &AtomicBool) {
        let mut calls_served: u64 = 0;

        while !self.shutting_down {
            let call = match self.backlog.pop_front() {
                Some(call) => call,
                None => match self.inbox.recv() {
                    Ok(Message::Call(call)) => call,
                    Ok(Message::Completion(_)) => continue,
                    Ok(Message::Shutdown) | Err(_) => break,
                },
            };

            if !alive.load(Ordering::Acquire) {
                let _caller_gone = call.reply.send(Err(RuntimeError::IsolateRecycled));

                continue;
            }

            let output = self.run_call(&call.function, call.args);
            let _caller_gone = call.reply.send(Ok(output));

            calls_served += 1;
            if calls_served >= self.spec.limits.calls_before_recycle {
                alive.store(false, Ordering::Release);
            }

            if !alive.load(Ordering::Acquire) {
                self.reject_queued_calls();
                break;
            }
        }

        self.reject_queued_calls();
    }

    fn reject_queued_calls(&mut self) {
        for call in self.backlog.drain(..) {
            let _caller_gone = call.reply.send(Err(RuntimeError::IsolateRecycled));
        }
        while let Ok(message) = self.inbox.try_recv() {
            if let Message::Call(call) = message {
                let _caller_gone = call.reply.send(Err(RuntimeError::IsolateRecycled));
            }
        }
    }

    fn run_call(&mut self, function: &str, args: Vec<serde_json::Value>) -> CallOutput {
        let started = Instant::now();
        let deadline = started + self.spec.limits.call_deadline;

        self.state.begin_call(deadline);

        let result = self.evaluate_call(function, args, deadline);

        let trace = self.state.end_call(&mut self.context);

        self.executor.clear();

        CallOutput {
            result,
            trace,
            elapsed: started.elapsed(),
        }
    }

    fn evaluate_call(
        &mut self,
        function: &str,
        args: Vec<serde_json::Value>,
        deadline: Instant,
    ) -> Result<serde_json::Value, CallFailure> {
        let global = self.context.global_object();
        let callee = global
            .get(JsString::from(function), &mut self.context)
            .ok()
            .and_then(|value| value.as_callable())
            .ok_or_else(|| CallFailure::FunctionMissing {
                function: function.to_owned(),
            })?;

        let mut js_args = Vec::with_capacity(args.len());

        for (index, argument) in args.iter().enumerate() {
            let value = JsValue::from_json(argument, &mut self.context).map_err(|error| {
                CallFailure::ArgumentConversion {
                    index,
                    message: error.to_string(),
                }
            })?;

            js_args.push(value);
        }

        let returned = callee
            .call(&JsValue::undefined(), &js_args, &mut self.context)
            .map_err(|error| self.thrown(error))?;

        self.context
            .run_jobs()
            .map_err(|error| self.thrown(error))?;

        let settled = match returned.as_promise() {
            Some(promise) => self.await_promise(&promise, deadline)?,
            None => returned,
        };

        let json = settled
            .to_json(&mut self.context)
            .map_err(|error| CallFailure::ResultConversion {
                message: error.to_string(),
            })?
            .unwrap_or(serde_json::Value::Null);

        let limit = self.spec.limits.max_result_bytes;
        let size = serde_json::to_vec(&json)
            .map(|bytes| bytes.len())
            .unwrap_or(usize::MAX);

        if size > limit {
            return Err(CallFailure::ResultTooLarge { limit });
        }
        Ok(json)
    }

    fn await_promise(
        &mut self,
        promise: &JsPromise,
        deadline: Instant,
    ) -> Result<JsValue, CallFailure> {
        loop {
            match promise.state() {
                PromiseState::Fulfilled(value) => return Ok(value),
                PromiseState::Rejected(reason) => {
                    return Err(CallFailure::Thrown {
                        message: describe_value(&reason, &mut self.context),
                    });
                }
                PromiseState::Pending => {}
            }

            let now = Instant::now();

            if now >= deadline {
                return Err(CallFailure::DeadlineExceeded {
                    deadline: self.spec.limits.call_deadline,
                });
            }

            let next_timer = self.executor.next_timer_in(&self.context);

            if !self.state.has_pending_ops() && next_timer.is_none() {
                return Err(CallFailure::Stalled);
            }

            let wait = next_timer
                .map_or(deadline - now, |timer| timer.min(deadline - now))
                .max(Duration::from_millis(1));

            match self.inbox.recv_timeout(wait) {
                Ok(Message::Completion(completion)) => {
                    self.state
                        .complete(completion, &mut self.context)
                        .map_err(|error| self.thrown(error))?;
                }
                Ok(Message::Call(call)) => self.backlog.push_back(call),
                Ok(Message::Shutdown) => {
                    self.shutting_down = true;
                    return Err(CallFailure::ShuttingDown);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(CallFailure::ShuttingDown),
            }

            self.context
                .run_jobs()
                .map_err(|error| self.thrown(error))?;
        }
    }

    fn thrown(&mut self, error: JsError) -> CallFailure {
        CallFailure::Thrown {
            message: describe_error(error, &mut self.context),
        }
    }
}

fn describe_error(error: JsError, context: &mut Context) -> String {
    match error.try_native(context) {
        Ok(native) => native.to_string(),
        Err(_) => {
            let fallback = error.to_string();
            match error.into_opaque(context) {
                Ok(value) => describe_value(&value, context),
                Err(_) => fallback,
            }
        }
    }
}

fn describe_value(value: &JsValue, context: &mut Context) -> String {
    if let Some(object) = value.as_object() {
        let message = object
            .get(boa_engine::js_string!("message"), context)
            .ok()
            .filter(|message| !message.is_undefined());
        if let Some(message) = message {
            let name = object
                .get(boa_engine::js_string!("name"), context)
                .ok()
                .and_then(|name| name.as_string().map(|text| text.to_std_string_escaped()))
                .unwrap_or_else(|| "Error".to_owned());
            let text = message
                .to_string(context)
                .map(|text| text.to_std_string_escaped())
                .unwrap_or_default();

            return format!("{name}: {text}");
        }
    }

    value
        .to_string(context)
        .map(|text| text.to_std_string_escaped())
        .unwrap_or_else(|_| value.display().to_string())
}
