use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::models::manager::ModelManager;
use crate::monitoring::performance::{PerformanceSnapshot, ThroughputInterval};
use super::policy::{AdaptationStrategy, ControllerConfig};

pub struct AdaptiveController {
    config: ControllerConfig,
    last_switch_at: Option<Instant>,
    healthy_since: Option<Instant>,
    last_evaluation_at: Option<Instant>,
    last_overload_warning_at: Option<Instant>,
    // snapshot at beginning of interval
    throughput_start: Option<PerformanceSnapshot>,
    // most recent throughput measurement
    latest_throughput: Option<ThroughputInterval>,
}

impl AdaptiveController {
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config,
            last_switch_at: None,
            healthy_since: None,
            last_evaluation_at: None,
            last_overload_warning_at: None,
            throughput_start: None,
            latest_throughput: None,
        }
    }

    pub fn reset(&mut self) {
        self.last_switch_at = None;
        self.healthy_since = None;
        self.last_evaluation_at = None;
        self.last_overload_warning_at = None;
        self.throughput_start = None;
        self.latest_throughput = None;
    }

    fn update_throughput(&mut self, snapshot: &PerformanceSnapshot) -> bool {
        // check strategy
        if self.config.strategy != AdaptationStrategy::ThroughputAware {
            return false;
        }

        // get the previous throughput_start, otherwise set it to current
        let Some(previous) = self.throughput_start else {
            self.throughput_start = Some(*snapshot);
            return false;
        };

        // make sure enough time has passed
        let elapsed = snapshot.captured_at.duration_since(previous.captured_at);
        if elapsed < self.config.throughput_interval {
            return false;
        }

        // calculate throughput
        self.latest_throughput = snapshot.throughput_since(&previous);

        // set the start throughput for the next interval
        self.throughput_start = Some(*snapshot);

        // Temporary logging for testing throughput measurements
        if let Some(sample) = self.latest_throughput {
            let seconds = sample.elapsed.as_secs_f64();

            info!(
            "Throughput: input={:.2} objects/s, output={:.2} objects/s | Received={}, Published={}, Discarded={}",
            sample.received as f64 / seconds,
            sample.published as f64 / seconds,
            sample.received,
            sample.published,
            sample.discarded
            );
        }

        self.latest_throughput.is_some()
    }

    fn reset_throughput(&mut self, snapshot: &PerformanceSnapshot) {
        if self.config.strategy != AdaptationStrategy::ThroughputAware {
            return;
        }

        self.throughput_start = Some(*snapshot);
        self.latest_throughput = None;
    }

    fn should_downgrade(&self, now: Instant, fresh_throughput: bool) -> bool {
        match self.config.strategy {
            AdaptationStrategy::ThresholdBased => {
                self.last_switch_at.map_or(true, |last| now.duration_since(last) >= self.config.downgrade_cooldown)
            }

            AdaptationStrategy::ThroughputAware => {
                fresh_throughput && self.latest_throughput.is_some_and(|sample| sample.published < sample.received)
            }
        }
    }

    fn should_upgrade(&mut self, now: Instant, fresh_throughput: bool) -> bool {
        match self.config.strategy {
            AdaptationStrategy::ThresholdBased => {
                let healthy_since = *self.healthy_since.get_or_insert(now);
                now.duration_since(healthy_since) >= self.config.healthy_duration
            }

            AdaptationStrategy::ThroughputAware => {
                fresh_throughput && self.latest_throughput.is_some_and(|sample| {
                    sample.received > 0
                        && sample.published > 0
                        && sample.discarded == 0
                        && sample.published.saturating_add(1) >= sample.received
                })
            }
        }
    }

    pub fn evaluate(&mut self, snapshot: &PerformanceSnapshot, manager: &mut ModelManager) {
        let now = Instant::now();

        let fresh_throughput = self.update_throughput(snapshot);

        // if evaluation is interrupted, reset healthy timer
        if self.last_evaluation_at.is_some_and(|last| now.duration_since(last) > self.config.max_evaluation_gap) {
            self.healthy_since = None;
        }

        self.last_evaluation_at = Some(now);

        let oldest_age = snapshot.oldest_frame_age;

        // normal and critical downgrades
        if oldest_age >= self.config.downgrade_threshold {
            self.healthy_since = None;

            let critical = oldest_age >= self.config.critical_threshold;
            let previous_model = manager.active_config().name;

            let switched = if critical {
                // Critical downgrade
                manager.downgrade_to_smallest()
            } else if self.should_downgrade(now, fresh_throughput) {
                manager.downgrade()
            } else {
                false
            };

            if switched {
                self.last_switch_at = Some(now);
                self.reset_throughput(snapshot);

                let reason = if critical {
                    "Critical downgrade"
                } else {
                    "Downgrade"
                };

                info!(
                    "{}: {} -> {} | Oldest age: {:.1}ms | Suspected bottleneck: {}",
                    reason,
                    previous_model,
                    manager.active_config().name,
                    oldest_age.as_secs_f64() * 1000.0,
                    suspected_bottleneck(snapshot)
                );

                info!(
                    "Pending: decode={}, analysis={}, publish={} | Timings: decode={:?}, analysis={:?}, publish={:?}",
                    snapshot.pending_decode,
                    snapshot.pending_analysis,
                    snapshot.pending_publish,
                    snapshot.decoding_time,
                    snapshot.analysis_time,
                    snapshot.publishing_time
                );
            }

            // Warn when trying to downgrade from the smallest model
            if manager.is_smallest() && oldest_age >= self.config.latency_budget {
                if self.last_overload_warning_at.map_or(true, |last| now.duration_since(last) >= Duration::from_secs(1)) {
                    warn!(
                        "Latency budget reached with smallest model | Oldest age: {:.1}ms | Suspected bottleneck: {}",
                        oldest_age.as_secs_f64() * 1000.0,
                        suspected_bottleneck(snapshot)
                    );

                    self.last_overload_warning_at = Some(now);
                }
            }

            return;
        }

        // Determine whether the entire pipeline is healthy
        let healthy = oldest_age < self.config.upgrade_threshold
            && snapshot.total_latency.is_some_and(|latency| latency < self.config.upgrade_threshold);
        // Maintain current model if the pipeline is not healthy
        if !healthy {
            self.healthy_since = None;
            return;
        }

        if !self.should_upgrade(now, fresh_throughput) {
            return;
        }

        // try to upgrade
        let previous_model = manager.active_config().name;

        if manager.upgrade() {
            self.last_switch_at = Some(now);
            self.reset_throughput(snapshot);

            info!(
                "Upgrade: {} -> {} | Oldest age: {:.1}ms | healthy performance",
                previous_model,
                manager.active_config().name,
                oldest_age.as_secs_f64() * 1000.0
            );
        }

        // reset healthy timer for threshold adaptation
        self.healthy_since = None;
    }
}

// Estimate which stage is the bottleneck
fn suspected_bottleneck(snapshot: &PerformanceSnapshot) -> &'static str {
    // Check publisher first because publication backpressure
    // can cause an analysis backlog
    if snapshot.pending_publish > 1 {
        "Publisher"
    } else if snapshot.pending_decode > snapshot.pending_analysis {
        "Decoder"
    } else if snapshot.pending_analysis > 0 {
        "Analysis"
    } else if snapshot.pending_publish > 0 {
        "Publisher"
    } else {
        "Unknown"
    }
}