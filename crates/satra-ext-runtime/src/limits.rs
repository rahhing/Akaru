use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Limits {
    pub call_deadline: Duration,
    pub loop_iteration_limit: u64,
    pub recursion_limit: usize,
    pub max_result_bytes: usize,
    pub max_sleep: Duration,
    pub calls_before_recycle: u64,
    pub thread_stack_bytes: usize,
    pub max_log_lines: usize,
    pub max_traced_requests: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            call_deadline: Duration::from_secs(30),
            loop_iteration_limit: 10_000_000,
            recursion_limit: 1_024,
            max_result_bytes: 16 * 1024 * 1024,
            max_sleep: Duration::from_secs(10),
            calls_before_recycle: 2_000,
            thread_stack_bytes: 32 * 1024 * 1024,
            max_log_lines: 500,
            max_traced_requests: 500,
        }
    }
}
