/// Receives decoded frames, runs model inference, and generates filter metadata.
use tokio::sync::mpsc;
use tracing::info;
use anyhow::Result;
use crate::analysis::yolo26;
use crate::models::manager::ModelManager;
use crate::media::frame::DecodedFrame;
use std::time::Instant;
use super::filter_metadata::{FilterMetadata, FilterAction, DetectionBox, PendingMetadata};
use super::preprocessor::Preprocessor;
use std::sync::Mutex;
use crate::monitoring::performance::PerformanceMonitor;
use crate::adaptation::controller::AdaptiveController;
use crate::experiment::controller::ExperimentController;
use crate::experiment::config::ENABLE_ADAPTATION;
use crate::experiment::config::settings;
use crate::experiment::recorder;

pub fn run(
    mut frame_rx: mpsc::Receiver<DecodedFrame>,
    metadata_tx: mpsc::Sender<PendingMetadata>,
    mut manager: ModelManager,
    mut controller: AdaptiveController,
    monitor: &Mutex<PerformanceMonitor>,
    mut experiment: Option<ExperimentController>,
) -> Result<()> {

    // Select and load the initial model
    let mut preprocessor = Preprocessor::new();

    info!("Analyzer started with model: {}", manager.active_model().config.name);

    let mut count = 0u64;

    let mut previous_model = manager.active_config().name;

    // Receive decoded frames until the channel closes
    while let Some(frame) = frame_rx.blocking_recv() {
        let total_start = Instant::now();

        // simulate compute constraints
        if let Some(experiment) = &mut experiment {
            if experiment.on_frame(frame.pts_us) {
                controller.reset();

                if let Some(source) = frame.source {
                    recorder::event(total_start, format_args!("START,{},{},{}", frame.pts_us.unwrap(), source.group_id, source.object_id));
                }

                info!("Experiment initial model: {} | Adaptive: {}",
            manager.active_config().name, settings().adaptive);
            }
        }
        let experiment_elapsed = experiment.as_ref().and_then(|e| e.elapsed());

        let received_at = frame.received_at;
        let queue_wait = total_start.duration_since(frame.decoded_at);

        // evaluate current performance and adapt model
        let adaptation_enabled = experiment.is_none()
            || (experiment_elapsed.is_some() && settings().adaptive);

        if adaptation_enabled {
            let snapshot = monitor.lock().unwrap().snapshot();
            controller.evaluate(&snapshot, &mut manager);
        }

        let model = manager.active_model();
        let config = model.config;

        // Prepare the decoded frame for model inference
        let start = Instant::now();
        let prepared = preprocessor.prepare(frame, config.input_size)?;
        let preprocessing_time = start.elapsed();

        let source = prepared.source;
        let pts_us = prepared.pts_us;

        //test
        let inference_start = Instant::now();

        // Run model inference and postprocessing
        let detections = yolo26::detect(&mut model.session, prepared)?;


        // Simulate inference slowdown
        let inference_time = inference_start.elapsed();
        ExperimentController::apply_slowdown(experiment_elapsed, inference_time);

        let analysis_time = total_start.elapsed();

        if let Some(source) = source {
            recorder::event(total_start, format_args!("ANALYZED,{},{},{},{},{},{:.3},{:.3}",
                  source.group_id,
                  source.object_id,
                  pts_us.map(|pts| pts.to_string()).unwrap_or_default(),
                  config.name,
                  u8::from(!detections.is_empty()),
                  inference_time.as_secs_f64() * 1000.0,
                  analysis_time.as_secs_f64() * 1000.0));
        }

        if config.name != previous_model {
            info!("First frame after switch: {} -> {} | Analysis time: {:?}", previous_model, config.name, analysis_time);

            previous_model = config.name;
        }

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