use std::time::{Duration, Instant};
use tracing::info;
use super::marker::SharedLoopMarker;
use super::config::*;

pub struct ExperimentController {
    marker: SharedLoopMarker,
    started_at: Option<Instant>,
    finished: bool,
}

impl ExperimentController {
    pub fn new(marker: SharedLoopMarker) -> Self {
        Self {
            marker,
            started_at: None,
            finished: false,
        }
    }

    // Returns true when a new experiment starts
    pub fn on_frame(&mut self, pts_us: Option<i64>) -> bool {
        if self.finished {
            return false;
        }

        if let Some(started_at) = self.started_at {
            if started_at.elapsed() >= Duration::from_secs(EXPERIMENT_DURATION_SECS) {
                self.finished = true;
                info!("Experiment finished");
            }

            return false;
        }

        let Some(pts_us) = pts_us else {
            return false;
        };

        let Some(marker) = *self.marker.lock().unwrap() else {
            return false;
        };

        let target_pts = marker.start_pts_us + START_OFFSET_US;

        if pts_us != target_pts {
            return false;
        }

        self.started_at = Some(Instant::now());

        info!("Experiment started: loop={}, PTS={}", marker.loop_number, pts_us);

        true
    }

    pub fn elapsed(&self) -> Option<Duration> {
        if self.finished {
            return None;
        }

        self.started_at.map(|start| start.elapsed())
    }
    pub fn apply_slowdown(elapsed: Option<Duration>, inference_time: Duration) {
        if let Some(elapsed) = elapsed {
            if elapsed >= Duration::from_secs(SLOWDOWN_START_SECS) && elapsed < Duration::from_secs(settings().slowdown_end_secs) {
                std::thread::sleep(inference_time * (SLOWDOWN_MULTIPLIER - 1));
            }
        }
    }
}