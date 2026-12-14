use std::time::Duration;
use crate::adaptation::policy::{AdaptationStrategy, ControllerConfig};

// experiment timing
pub const START_OFFSET_US: i64 = 3_000_000;
pub const EXPERIMENT_DURATION_SECS: u64 = 80;

// simulated compute constraints
pub const SLOWDOWN_START_SECS: u64 = 20;
pub const SLOWDOWN_END_SECS: u64 = 60;
pub const SLOWDOWN_MULTIPLIER: u32 = 4;

// model selection for experiment
pub const STARTING_MODEL: &str = "yolo26x";
pub const ENABLE_ADAPTATION: bool = true;

// independent adaptive controller configuration
pub fn controller_config() -> ControllerConfig {
    ControllerConfig {
        strategy: AdaptationStrategy::ThroughputAware,
        throughput_interval: Duration::from_millis(500),
        latency_budget: Duration::from_secs(3),
        upgrade_threshold: Duration::from_millis(250),
        downgrade_threshold: Duration::from_secs(1),
        critical_threshold: Duration::from_millis(2500),
        healthy_duration: Duration::from_secs(5),
        downgrade_cooldown: Duration::from_millis(500),
        max_evaluation_gap: Duration::from_millis(500),
    }
}