use std::time::Duration;

pub struct ControllerConfig {
    // Maximum allowed latency from receive to publish
    pub latency_budget: Duration,
    // oldest frame age to upgrade
    pub upgrade_threshold: Duration,
    // oldest frame age to downgrade
    pub downgrade_threshold: Duration,
    // oldest frame age to critical switch (jump to smallest model)
    pub critical_threshold: Duration,
    // time required before upgrading, ex must remain healthy for 5 seconds before upgrading
    pub healthy_duration: Duration,
    // minimum time before downgrading, ex must wait 500ms till downgrading again, unless critical
    pub downgrade_cooldown: Duration,
    // prevents long periods without receiving video from counting towards healthy duration
    pub max_evaluation_gap: Duration,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            latency_budget: Duration::from_secs(3),
            upgrade_threshold: Duration::from_millis(250),
            downgrade_threshold: Duration::from_secs(1),
            critical_threshold: Duration::from_millis(2500),
            healthy_duration: Duration::from_secs(5),
            downgrade_cooldown: Duration::from_millis(500),
            max_evaluation_gap: Duration::from_millis(500),
        }
    }
}