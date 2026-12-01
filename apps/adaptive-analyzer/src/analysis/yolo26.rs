// Loads YOLO26 models, runs inference, and postprocesses predictions.
use anyhow::{Context, Result, bail};
use ort::{ep, session::Session};
use ort::value::TensorRef;
use std::time::Instant;
use tracing::debug;

use crate::media::frame::{PreparedFrame, Letterbox};
use super::model::{ModelConfig, MODELS_DIR};

const GUN_CLASS_ID: f32 = 144.0;
const CONFIDENCE_THRESHOLD: f32 = 0.10;

#[derive(Debug)]
pub struct Detection {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub confidence: f32,
}

pub fn load_cpu(config: &ModelConfig) -> Result<Session> {
    load_model(config, ep::CPU::default().build())
}

pub fn load_gpu(config: &ModelConfig) -> Result<Session> {
    load_model(config, ep::CUDA::default().build().error_on_failure())
}

fn load_model(config: &ModelConfig, provider: ep::ExecutionProviderDispatch) -> Result<Session> {
    let path = format!("{}/{}", MODELS_DIR, config.filename);

    let environment = ort::init().build().context("Failed to initialize ONNX Runtime")?;

    let session = Session::builder(&environment)?
        .with_execution_providers([provider])
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .commit_from_file(&path)
        .with_context(|| format!("Failed to load ONNX model: {path}"))?;

    Ok(session)
}

/// Gets detection boxes from the inference output.
fn postprocess(predictions: &[f32], letterbox: &Letterbox) -> Vec<Detection> {
    let mut detections = Vec::new();

    let source_width = letterbox.source_width as f32;
    let source_height = letterbox.source_height as f32;

    let pad_x = letterbox.pad_x as f32;
    let pad_y = letterbox.pad_y as f32;
    let scale = letterbox.scale;

    for prediction in predictions.chunks_exact(6) {
        let confidence = prediction[4];
        let class_id = prediction[5];

        if !prediction.iter().all(|value| value.is_finite()) {
            continue;
        }

        // if confidence >= 0.10 {
        //     println!(
        //         "Prediction: class={}, confidence={:.4}",
        //         class_id,
        //         confidence
        //     );
        // }

        if class_id != GUN_CLASS_ID || confidence < CONFIDENCE_THRESHOLD {
            continue;
        }

        // Remove padding and map coordinates to the original frame
        let x1 = ((prediction[0] - pad_x) / scale).clamp(0.0, source_width);
        let y1 = ((prediction[1] - pad_y) / scale).clamp(0.0, source_height);
        let x2 = ((prediction[2] - pad_x) / scale).clamp(0.0, source_width);
        let y2 = ((prediction[3] - pad_y) / scale).clamp(0.0, source_height);

        if x2 <= x1 || y2 <= y1 {
            continue;
        }

        // Normalize coordinates
        detections.push(Detection {
            x: x1 / source_width,
            y: y1 / source_height,
            width: (x2 - x1) / source_width,
            height: (y2 - y1) / source_height,
            confidence,
        });
    }

    detections
}

/// Runs YOLO26 inference on one prepared video frame.
pub fn detect(session: &mut Session, frame: PreparedFrame<'_>) -> Result<Vec<Detection>> {
    let input_width = frame.letterbox.input_width as usize;
    let input_height = frame.letterbox.input_height as usize;

    // Construct the ONNX input tensor
    // Shape: [batch, channels, height, width]
    let start = Instant::now();
    let input = TensorRef::from_array_view(([1usize, 3, input_height, input_width], frame.input))?;
    let tensor_ms = start.elapsed().as_secs_f64() * 1000.0;

    // Run ONNX inference
    let start = Instant::now();
    let outputs = session.run(ort::inputs![input])?;
    let inference_ms = start.elapsed().as_secs_f64() * 1000.0;

    // Extract the model's predictions
    let (shape, predictions) = outputs["output0"].try_extract_tensor::<f32>()?;

    if shape.len() != 3 || shape[0] != 1 || shape[2] != 6 {
        bail!("Unexpected YOLO26 output shape: {shape:?}");
    }

    // Postprocess predictions
    let start = Instant::now();
    let detections = postprocess(predictions, &frame.letterbox);
    let postprocess_ms = start.elapsed().as_secs_f64() * 1000.0;

    debug!(
        "YOLO26 timing: tensor={:.2}ms, inference={:.2}ms, postprocess={:.2}ms",
        tensor_ms, inference_ms, postprocess_ms
    );

    Ok(detections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::model::MODELS;

    #[test]
    fn loads_yolo26n() -> Result<()> {
        let _session = load_gpu(&MODELS[0])?;
        std::thread::sleep(std::time::Duration::from_secs(5));

        Ok(())
    }
}