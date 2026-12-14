use std::sync::OnceLock;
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
pub const SCENARIO: &str = "sustained";


#[derive(Debug)]
pub struct ExperimentSettings {
    pub starting_model: String,
    pub adaptive: bool,
    pub strategy: AdaptationStrategy,
    pub slowdown_end_secs: u64,
}

static SETTINGS: OnceLock<ExperimentSettings> = OnceLock::new();

pub fn settings() -> &'static ExperimentSettings {
    SETTINGS.get_or_init(|| {
        let scenario = std::env::var("MOQ_EXP_SCENARIO")
            .unwrap_or_else(|_| SCENARIO.to_string());

        let slowdown_end_secs = match scenario.as_str() {
            "short" => 22,
            "prolonged" => 30,
            "sustained" => 80,
            _ => panic!("Invalid experiment scenario: {}", scenario),
        };

        let strategy = match std::env::var("MOQ_EXP_STRATEGY").as_deref() {
            Ok("threshold") => AdaptationStrategy::ThresholdBased,
            Ok("throughput") | Err(_) => AdaptationStrategy::ThroughputAware,
            _ => panic!("Invalid adaptation strategy"),
        };

        ExperimentSettings {
            starting_model: std::env::var("MOQ_EXP_MODEL")
                .unwrap_or_else(|_| STARTING_MODEL.to_string()),
            adaptive: std::env::var("MOQ_EXP_ADAPTIVE")
                .map(|value| value.parse::<bool>().expect("Invalid adaptive setting"))
                .unwrap_or(ENABLE_ADAPTATION),
            strategy,
            slowdown_end_secs,
        }
    })
}


// independent adaptive controller configuration
pub fn controller_config() -> ControllerConfig {
    ControllerConfig {
        strategy: settings().strategy,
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