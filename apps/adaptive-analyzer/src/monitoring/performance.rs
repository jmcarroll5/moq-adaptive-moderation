// inference timing, fps, queue size, backlog, deadlines
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tracing::info;

struct PendingFrameTiming {
    pts_us: Option<i64>,
    decoded_at: Instant,
}

pub struct PerformanceSnapshot {
    pub outstanding_frames: usize,
    pub backlog_duration: Option<Duration>,
    pub oldest_frame_age: Duration,
}

#[derive(Default)]
pub struct PerformanceMonitor {
    pending_frames: VecDeque<PendingFrameTiming>,
    last_completed_pts_us: Option<i64>,

    total_received: u64,
    total_decoded: u64,
    total_processed: u64,
    total_published: u64,

    decoding_time: Option<Duration>,
    queue_wait_time: Option<Duration>,
    preprocessing_time: Option<Duration>,
    analysis_time: Option<Duration>,
    publishing_time: Option<Duration>,
    total_latency: Option<Duration>,
}

pub fn spawn_reporter(monitor: Arc<Mutex<PerformanceMonitor>>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.tick().await;

        loop {
            interval.tick().await;

            let report = monitor.lock().unwrap().report();
            info!("{}", report);
        }
    })
}

impl PerformanceMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_received(&mut self) {
        self.total_received += 1;
    }

    pub fn record_decoded(&mut self, pts_us: Option<i64>, decoding_time: Option<Duration>) {
        self.pending_frames.push_back(PendingFrameTiming {
            pts_us,
            decoded_at: Instant::now(),
        });

        self.total_decoded += 1;
        self.decoding_time = decoding_time;
    }

    pub fn record_completed(&mut self, pts_us: Option<i64>, queue_wait: Duration, preprocessing: Duration, analysis: Duration) {
        self.pending_frames.pop_front();
        self.last_completed_pts_us = pts_us;
        self.total_processed += 1;

        self.queue_wait_time = Some(queue_wait);
        self.preprocessing_time = Some(preprocessing);
        self.analysis_time = Some(analysis);
    }

    pub fn record_published(&mut self, publishing: Duration, total_latency: Option<Duration>) {
        self.total_published += 1;

        self.publishing_time = Some(publishing);
        self.total_latency = total_latency;
    }

    pub fn snapshot(&self) -> PerformanceSnapshot {
        let oldest_frame_age = self.pending_frames.front()
            .map(|frame| frame.decoded_at.elapsed())
            .unwrap_or_default();

        let backlog_duration = if self.pending_frames.is_empty() {
            Some(Duration::ZERO)
        } else {
            let newest_pts = self.pending_frames.back().and_then(|frame| frame.pts_us);
            let reference_pts = self.last_completed_pts_us.or_else(|| {
                self.pending_frames.front().and_then(|frame| frame.pts_us)
            });

            newest_pts.zip(reference_pts)
                .and_then(|(newest, reference)| newest.checked_sub(reference))
                .and_then(|difference| u64::try_from(difference).ok())
                .map(Duration::from_micros)
        };

        PerformanceSnapshot {
            outstanding_frames: self.pending_frames.len(),
            backlog_duration,
            oldest_frame_age,
        }
    }

    pub fn report(&self) -> String {
        let snapshot = self.snapshot();

        format!(
            "Frames: received={}, decoded={}, processed={}, published={} | Buffer: outstanding={}, backlog={}ms, oldest={}ms | Timings (ms): decode={}, wait={}, preprocess={}, analysis={}, publish={}, total={}",
            self.total_received,
            self.total_decoded,
            self.total_processed,
            self.total_published,
            snapshot.outstanding_frames,
            format_ms(snapshot.backlog_duration),
            format_ms(Some(snapshot.oldest_frame_age)),
            format_ms(self.decoding_time),
            format_ms(self.queue_wait_time),
            format_ms(self.preprocessing_time),
            format_ms(self.analysis_time),
            format_ms(self.publishing_time),
            format_ms(self.total_latency)
        )
    }

}

fn format_ms(duration: Option<Duration>) -> String {
    match duration {
        Some(duration) => format!("{:.3}", duration.as_secs_f64() * 1000.0),
        None => "N/A".to_string(),
    }
}