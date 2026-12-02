use anyhow::{Context, Result};
use ort::ep;
use ort::session::Session;
use super::config::{ModelConfig, MODELS_DIR};
use std::time::Instant;
use tracing::info;
use ort::environment::Environment;
use ort::value::TensorRef;
pub fn load_cpu(config: &ModelConfig, environment: &Environment) -> anyhow::Result<Session> {
    load_model(config, environment, ep::CPU::default().build())
}

pub fn load_gpu(config: &ModelConfig, environment: &Environment) -> anyhow::Result<Session> {
    load_model(config, environment, ep::CUDA::default().build().error_on_failure())
}

fn load_model(config: &ModelConfig, environment: &Environment, provider: ep::ExecutionProviderDispatch) -> anyhow::Result<Session> {
    let start = Instant::now();
    let path = format!("{}/{}", MODELS_DIR, config.filename);

    let session = Session::builder(&environment)?
        .with_execution_providers([provider])
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .commit_from_file(&path)
        .with_context(|| format!("Failed to load ONNX model: {path}"))?;

    info!("Loaded {} in {:.2}ms", config.name, start.elapsed().as_secs_f64() * 1000.0);

    Ok(session)
}

pub fn warm_up(session: &mut Session, config: &ModelConfig) -> Result<()> {
    let start = Instant::now();
    let size = config.input_size;

    // dummy tensor to warmup the model
    let data = vec![0.0f32; 3 * size * size];

    // run inference
    for _ in 0..3 {
        let input = TensorRef::from_array_view(([1usize, 3, size, size], data.as_slice()))?;
        let _outputs = session.run(ort::inputs![input])?;
    }

    info!("Warmed up {} in {:.2}ms", config.name, start.elapsed().as_secs_f64() * 1000.0);

    Ok(())
}