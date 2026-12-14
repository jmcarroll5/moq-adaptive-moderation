// inference timing, fps, queue size, backlog, deadlines
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tracing::info;

use crate::media::frame::VideoObjectId;
use crate::experiment::recorder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessingStage {
    Received,
    Decoded,
    Analyzed,
}

struct PendingObject {
    received_at: Instant,
    pts_us: Option<i64>,
    stage: ProcessingStage,
}

#[derive(Clone, Copy)]
pub struct PerformanceSnapshot {
    // time snapshot was taken
    pub captured_at: Instant,
    // number of received objects that have not been published
    pub outstanding_objects: usize,
    // number of objects waiting for or currently decoding
    pub pending_decode: usize,
    // number of objects waiting for or currently being analyzed
    pub pending_analysis: usize,
    // number of objects waiting for or currently publishing metadata
    pub pending_publish: usize,
    // amount of time analysis is behind, calculated using pts
    pub analysis_backlog_duration: Option<Duration>,
    // time since receiving the oldest video object
    pub oldest_frame_age: Duration,
    // latency from receiving till publishing
    pub total_latency: Option<Duration>,
    // Receive to decode latency of the last decoded frame
    pub decoding_time: Option<Duration>,
    // Preprocessing, analysis, and postprocessing time of the last processed frame
    pub analysis_time: Option<Duration>,
    // time of the last published object
    pub publishing_time: Option<Duration>,

    // used for throughput calculation
    total_received: u64,
    total_published: u64,
    total_discarded: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct ThroughputInterval {
    pub elapsed: Duration,
    pub received: u64,
    pub published: u64,
    pub discarded: u64,
}

impl PerformanceSnapshot {
    pub fn throughput_since(&self, previous: &Self) -> Option<ThroughputInterval> {
        let elapsed = self.captured_at.checked_duration_since(previous.captured_at)?;

        if elapsed.is_zero() {
            return None;
        }

        Some(ThroughputInterval {
            elapsed,
            received: self.total_received.checked_sub(previous.total_received)?,
            published: self.total_published.checked_sub(previous.total_published)?,
            discarded: self.total_discarded.checked_sub(previous.total_discarded)?,
        })
    }
}

#[derive(Default)]
pub struct PerformanceMonitor {
    pending_objects: HashMap<VideoObjectId, PendingObject>,
    last_completed_pts_us: Option<i64>,

    total_received: u64,
    total_decoded: u64,
    total_processed: u64,
    total_published: u64,
    total_discarded: u64,

    // latency of last object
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

    pub fn record_received(&mut self, source: VideoObjectId, received_at: Instant) {
        recorder::event(received_at, format_args!("RX,{},{}", source.group_id, source.object_id));

        self.total_received += 1;

        self.pending_objects.entry(source).or_insert(PendingObject {
            received_at,
            pts_us: None,
            stage: ProcessingStage::Received,
        });
    }

    pub fn record_decoded(&mut self, source: Option<VideoObjectId>, pts_us: Option<i64>, decoding_time: Option<Duration>) {
        self.total_decoded += 1;
        self.decoding_time = decoding_time;

        if let Some(object) = source.and_then(|source| self.pending_objects.get_mut(&source)) {
            object.pts_us = pts_us;
            object.stage = ProcessingStage::Decoded;
        }
    }

    pub fn record_completed(&mut self, source: Option<VideoObjectId>, queue_wait: Duration, preprocessing: Duration, analysis: Duration) {
        self.total_processed += 1;

        self.queue_wait_time = Some(queue_wait);
        self.preprocessing_time = Some(preprocessing);
        self.analysis_time = Some(analysis);

        if let Some(object) = source.and_then(|source| self.pending_objects.get_mut(&source)) {
            object.stage = ProcessingStage::Analyzed;
            self.last_completed_pts_us = object.pts_us;
        }
    }

    pub fn record_published(&mut self, source: VideoObjectId, publishing: Duration, total_latency: Option<Duration>) {
        self.pending_objects.remove(&source);
        self.total_published += 1;

        self.publishing_time = Some(publishing);
        self.total_latency = total_latency;
    }

    pub fn record_discarded(&mut self, source: VideoObjectId) {
        if self.pending_objects.remove(&source).is_some() {
            self.total_discarded += 1;

            recorder::event(Instant::now(), format_args!("DROP,{},{}", source.group_id, source.object_id));
        }
    }

    pub fn snapshot(&self) -> PerformanceSnapshot {
        let mut pending_decode = 0;
        let mut pending_analysis = 0;
        let mut pending_publish = 0;

        let mut oldest_received_at: Option<Instant> = None;
        let mut newest_pts: Option<i64> = None;
        let mut oldest_pts: Option<i64> = None;

        // Calculate all pending measurements in one traversal
        for object in self.pending_objects.values() {
            oldest_received_at = Some(oldest_received_at.map_or(
                object.received_at,
                |oldest| oldest.min(object.received_at),
            ));

            match object.stage {
                ProcessingStage::Received => {
                    pending_decode += 1;
                }

                ProcessingStage::Decoded => {
                    pending_analysis += 1;

                    if let Some(pts) = object.pts_us {
                        newest_pts = Some(newest_pts.map_or(pts, |newest| newest.max(pts)));
                        oldest_pts = Some(oldest_pts.map_or(pts, |oldest| oldest.min(pts)));
                    }
                }

                ProcessingStage::Analyzed => {
                    pending_publish += 1;
                }
            }
        }

        let captured_at = Instant::now();

        let oldest_frame_age = oldest_received_at
            .map(|received_at| received_at.elapsed())
            .unwrap_or_default();

        let analysis_backlog_duration = if pending_analysis == 0 {
            Some(Duration::ZERO)
        } else {
            let reference_pts = self.last_completed_pts_us.or(oldest_pts);

            newest_pts.zip(reference_pts)
                .and_then(|(newest, reference)| newest.checked_sub(reference))
                .and_then(|difference| u64::try_from(difference).ok())
                .map(Duration::from_micros)
        };

        PerformanceSnapshot {
            captured_at,
            outstanding_objects: self.pending_objects.len(),
            pending_decode,
            pending_analysis,
            pending_publish,
            analysis_backlog_duration,
            oldest_frame_age,
            total_latency: self.total_latency,
            decoding_time: self.decoding_time,
            analysis_time: self.analysis_time,
            publishing_time: self.publishing_time,
            total_received: self.total_received,
            total_published: self.total_published,
            total_discarded: self.total_discarded,
        }
    }

    pub fn report(&self) -> String {
        let snapshot = self.snapshot();

        format!(
            "Frames: received={}, decoded={}, processed={}, published={}, discarded={} | Pending: total={}, decode={}, analysis={}, publish={} | Buffer (ms): backlog={}, oldest={} | Timings (ms): decode={}, wait={}, preprocess={}, analysis={}, publish={}, total={}",
            self.total_received,
            self.total_decoded,
            self.total_processed,
            self.total_published,
            self.total_discarded,
            snapshot.outstanding_objects,
            snapshot.pending_decode,
            snapshot.pending_analysis,
            snapshot.pending_publish,
            format_ms(snapshot.analysis_backlog_duration),
            format_ms(Some(snapshot.oldest_frame_age)),
            format_ms(self.decoding_time),
            format_ms(self.queue_wait_time),
            format_ms(self.preprocessing_time),
            format_ms(self.analysis_time),
            format_ms(self.publishing_time),
            format_ms(snapshot.total_latency)
        )
    }

}

fn format_ms(duration: Option<Duration>) -> String {
    match duration {
        Some(duration) => format!("{:.3}", duration.as_secs_f64() * 1000.0),
        None => "N/A".to_string(),
    }
}