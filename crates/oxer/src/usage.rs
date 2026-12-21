//! What one agent run cost. Whatever the provider did not report stays `None`.
use serde::Serialize;

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

impl Usage {
    pub fn record(&mut self, call: &Self) {
        add(&mut self.input_tokens, call.input_tokens);
        add(&mut self.cached_input_tokens, call.cached_input_tokens);
        add(&mut self.output_tokens, call.output_tokens);
        if let Some(cost) = call.cost_usd {
            *self.cost_usd.get_or_insert(0.0) += cost;
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Usage::default()
    }
}

fn add(total: &mut Option<u64>, n: Option<u64>) {
    if let Some(n) = n {
        *total = Some(total.unwrap_or(0) + n);
    }
}
