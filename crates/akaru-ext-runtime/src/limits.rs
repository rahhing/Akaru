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
    pub max_fetches_per_call: usize,
    pub max_pending_fetches: usize,
    pub max_retained_response_bytes: usize,
    pub max_request_body_bytes: usize,
    pub max_request_headers: usize,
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
            max_fetches_per_call: 128,
            max_pending_fetches: 8,
            max_retained_response_bytes: 64 * 1024 * 1024,
            max_request_body_bytes: 4 * 1024 * 1024,
            max_request_headers: 128,
        }
    }
}

#[derive(Default)]
pub(crate) struct FetchBudget {
    requests: usize,
    response_bytes: usize,
}

impl FetchBudget {
    pub(crate) fn begin(&mut self, pending: usize, limits: &Limits) -> Result<(), &'static str> {
        if pending >= limits.max_pending_fetches {
            return Err("extension concurrent request limit reached");
        }
        if self.requests >= limits.max_fetches_per_call {
            return Err("extension request limit reached for this call");
        }
        self.requests += 1;
        Ok(())
    }

    pub(crate) fn retain(&mut self, bytes: usize, limits: &Limits) -> Result<(), &'static str> {
        if bytes
            > limits
                .max_retained_response_bytes
                .saturating_sub(self.response_bytes)
        {
            return Err("extension response budget reached for this call");
        }
        self.response_bytes += bytes;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_budget_counts_starts_and_retained_bytes_independently() {
        let limits = Limits {
            max_pending_fetches: 1,
            max_fetches_per_call: 2,
            max_retained_response_bytes: 8,
            ..Limits::default()
        };
        let mut budget = FetchBudget::default();
        assert!(budget.begin(0, &limits).is_ok());
        assert!(budget.begin(1, &limits).is_err());
        assert!(budget.begin(0, &limits).is_ok());
        assert!(budget.begin(0, &limits).is_err());
        assert!(budget.retain(5, &limits).is_ok());
        assert!(budget.retain(4, &limits).is_err());
        assert!(budget.retain(3, &limits).is_ok());
        assert!(budget.retain(1, &limits).is_err());
        assert!(FetchBudget::default().retain(8, &limits).is_ok());
    }
}
