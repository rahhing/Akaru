use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("isolate thread could not be spawned: {0}")]
    ThreadSpawn(std::io::Error),
    #[error("JavaScript engine could not be created: {message}")]
    EngineSetup { message: String },
    #[error("script {script} failed: {message}")]
    ScriptEvaluation { script: String, message: String },
    #[error("isolate stopped before answering")]
    IsolateStopped,
    #[error("isolate was recycled before the call ran")]
    IsolateRecycled,
    #[error("call to {function} did not return within {deadline:?}")]
    Unresponsive {
        function: String,
        deadline: Duration,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallFailure {
    #[error("function {function} is not defined")]
    FunctionMissing { function: String },
    #[error("argument {index} could not be passed to JavaScript: {message}")]
    ArgumentConversion { index: usize, message: String },
    #[error("{message}")]
    Thrown { message: String },
    #[error("deadline of {deadline:?} exceeded")]
    DeadlineExceeded { deadline: Duration },
    #[error("the returned promise can never settle")]
    Stalled,
    #[error("result could not be converted to JSON: {message}")]
    ResultConversion { message: String },
    #[error("result exceeds {limit} bytes")]
    ResultTooLarge { limit: usize },
    #[error("isolate is shutting down")]
    ShuttingDown,
}
