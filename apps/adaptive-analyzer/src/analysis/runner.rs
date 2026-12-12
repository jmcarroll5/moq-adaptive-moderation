/// Receives decoded frames, runs model inference, and generates filter metadata.
use tokio::sync::mpsc;
use tracing::info;
use anyhow::Result;
use crate::analysis::yolo26;
use crate::models::manager::ModelManager;
use crate::media::frame::DecodedFrame;
use std::time::{Duration, Instant};
use super::filter_metadata::{FilterMetadata, FilterAction, DetectionBox, PendingMetadata};
use super::preprocessor::Preprocessor;
use std::sync::Mutex;
use crate::monitoring::performance::PerformanceMonitor;

pub fn run(
    mut frame_rx: mpsc::Receiver<DecodedFrame>,
    metadata_tx: mpsc::Sender<PendingMetadata>,
    mut manager: ModelManager,
    monitor: &Mutex<PerformanceMonitor>,
) -> Result<()> {

    // Select and load the initial model
    let mut preprocessor = Preprocessor::new();

    info!("Analyzer started with model: {}", manager.active_model().config.name);

    let mut count = 0u64;

    // Receive decoded frames until the channel closes
    while let Some(frame) = frame_rx.blocking_recv() {

        //test switching by changing models every 100 frames
        // if count > 0 && count % 100 == 0 {
        //     if !manager.upgrade() {
        //         manager.switch_model("yolo26n")?;
        //     }
        // }

        let total_start = Instant::now();

        let received_at = frame.received_at;
        let queue_wait = total_start.duration_since(frame.decoded_at);

        let model = manager.active_model();
        let config = model.config;

        // Prepare the decoded frame for model inference
        let start = Instant::now();
        let prepared = preprocessor.prepare(frame, config.input_size)?;
        let preprocessing_time = start.elapsed();

        let source = prepared.source;
        let pts_us = prepared.pts_us;


        // Run model inference and postprocessing
        let detections = yolo26::detect(&mut model.session, prepared)?;

        // can simulate additional inference time here
        // if count >= 200 && count < 400 {
        //     std::thread::sleep(Duration::from_millis(75));
        // }

        
        let analysis_time = total_start.elapsed();

        count += 1;

        // Generate metadata if the original MoQ object is known
        let pending = if let Some(source) = source {
            // Determine the filtering action
            let action = if detections.is_empty() {
                FilterAction::Normal
            } else {
                FilterAction::Blur
            };

            // Convert model detections into metadata bounding boxes
            let boxes = detections.into_iter().map(|detection| DetectionBox {
                x: detection.x,
                y: detection.y,
                width: detection.width,
                height: detection.height,
                confidence: detection.confidence,
            }).collect();

            // Construct filter metadata
            let metadata = FilterMetadata {
                group_id: source.group_id,
                object_id: source.object_id,
                pts_us,
                model: config.name.to_string(),
                category: "gun".to_string(),
                action,
                detections: boxes,
            };

            Some(PendingMetadata { metadata, received_at })
        } else {
            None
        };

        monitor.lock().unwrap().record_completed(source, queue_wait, preprocessing_time, analysis_time);

        // Send metadata to the publisher
        if let Some(pending) = pending {
            metadata_tx.blocking_send(pending)?;
        }
    }

    info!("Analyzer finished: {} frames processed", count);

    Ok(())
}