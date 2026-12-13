// owns loaded models and tracks current active model
use anyhow::{Context, Result};
use ort::session::Session;
use ort::environment::Environment;
use tracing::info;
use super::config::ModelConfig;
use super::loader;
use std::time::Instant;

pub struct LoadedModel {
    pub config: ModelConfig,
    pub session: Session,
}

pub struct ModelManager {
    models: Vec<LoadedModel>,
    active_index: usize,
    environment: Environment,
}

impl ModelManager {
    pub fn new(configs: &[ModelConfig], initial_model: &str) -> Result<Self> {
        let active_index = configs.iter()
            .position(|config| config.name == initial_model)
            .context("Initial model not found")?;

        let environment = ort::init().build()
            .context("Failed to initialize ONNX Runtime")?;

        let mut models = Vec::new();

        for config in configs {
            let mut session = loader::load_gpu(config, &environment)
                .with_context(|| format!("Failed to preload: {}", config.name))?;

            // warm up each model
            loader::warm_up(&mut session, config)
                .with_context(|| format!("Failed to warm up: {}", config.name))?;

            models.push(LoadedModel {
                config: *config,
                session,
            });
        }

        Ok(Self {
            models,
            active_index,
            environment,
        })
    }

    pub fn active_model(&mut self) -> &mut LoadedModel {
        &mut self.models[self.active_index]
    }

    pub fn active_config(&self) -> ModelConfig {
        self.models[self.active_index].config
    }

    pub fn switch_model(&mut self, name: &str) -> Result<()> {
        let index = self.models.iter()
            .position(|model| model.config.name == name)
            .with_context(|| format!("Model not found: {}", name))?;

        self.switch_to_index(index);

        Ok(())
    }

    fn switch_to_index(&mut self, index: usize) {
        if index == self.active_index {
            return;
        }

        let start = Instant::now();

        let previous = self.models[self.active_index].config.name;
        self.active_index = index;
        let current = self.models[self.active_index].config.name;

        let switching_time = start.elapsed();
        info!("Switched model: {} -> {} | Switching time: {:?}", previous, current, switching_time);

        // info!("Switched model: {} -> {}", previous, current);
    }

    pub fn upgrade(&mut self) -> bool {
        if self.active_index + 1 >= self.models.len() {
            return false;
        }

        self.switch_to_index(self.active_index + 1);

        true
    }

    pub fn downgrade(&mut self) -> bool {
        if self.active_index == 0 {
            return false;
        }

        self.switch_to_index(self.active_index - 1);

        true
    }

    pub fn downgrade_to_smallest(&mut self) -> bool {
        if self.active_index == 0 {
            return false;
        }

        self.switch_to_index(0);

        true
    }

    pub fn is_smallest(&self) -> bool {
        self.active_index == 0
    }
}