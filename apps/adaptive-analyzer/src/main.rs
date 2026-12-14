mod cli;
mod stats;
mod moq;
mod media;
mod analysis;
mod adaptation;
mod models;
mod monitoring;
mod experiment;

use anyhow::Result;
use clap::Parser;
use tokio::sync::mpsc;
use cli::Cli;
use moq::connection::MoqConnection;
use moq::subscriber::SubscribeConfig;
use tracing::info;
use tracing_subscriber::{EnvFilter, filter::LevelFilter};
use moq::catalog::retrieve_video_init_segment;

use moq::publisher;
use crate::media::decoder;

use crate::models::config::MODELS;
use crate::models::manager::ModelManager;
use crate::adaptation::policy::{AdaptationStrategy, ControllerConfig};
use crate::adaptation::controller::AdaptiveController;

use std::sync::{Arc, Mutex};
use crate::monitoring::performance::{PerformanceMonitor, spawn_reporter};
use analysis::filter_metadata::PendingMetadata;

use crate::experiment::marker::SharedLoopMarker;
use crate::experiment::controller::ExperimentController;
use crate::experiment::config as experiment_config;

const METADATA_CHANNEL_CAPACITY: usize = 32;

#[tokio::main]
async fn main() -> Result<()> {
  init_logging();

  // start connection
  let cli = Cli::parse();
  info!("Starting adaptive analyzer: server={}, namespace={}, track={}", cli.server, cli.namespace, cli.track_name);
  let connection = MoqConnection::establish(&cli.server, cli.no_cert_validation, cli.transport).await?;

  // initialize model manager
  let experiment_enabled = cli.experiment && cli.track_name == "file";
  if experiment_enabled {
    experiment::recorder::initialize();
    info!("Experiment configuration: {:?}", experiment_config::settings());
  }

  // set initial model
  let initial_model = if experiment_enabled {
    experiment_config::settings().starting_model.as_str()
  } else {
    "yolo26n"
  };

  // Initialize model manager
  let manager = tokio::task::spawn_blocking(move || {
    ModelManager::new(MODELS, initial_model)
  }).await??;

  // Initialize adaptive controller
  // Initialize adaptive controller
  let controller_config = if experiment_enabled {
    experiment_config::controller_config()
  } else {
    ControllerConfig {
      strategy: AdaptationStrategy::ThroughputAware,
      ..ControllerConfig::default()
    }
  };
  info!("Experiment enabled: {}", experiment_enabled);
  info!("Initial model: {}", initial_model);
  info!("Adaptation strategy: {:?}", controller_config.strategy);
  let controller = AdaptiveController::new(controller_config);

  //Initialize monitor
  let monitor = Arc::new(Mutex::new(PerformanceMonitor::new()));
  let reporting_task = spawn_reporter(monitor.clone());

  // read catalog
  let init_segment = retrieve_video_init_segment(&connection, &cli.namespace, &cli.track_name).await?;
  info!("Retrieved initialization segment: {} bytes", init_segment.len());

  // Create channel for sending filter metadata from the analyzer to the publisher
  let (metadata_tx, metadata_rx) = mpsc::channel::<PendingMetadata>(METADATA_CHANNEL_CAPACITY);

  // filter track
  let publishing_connection = connection.connection.clone();
  let publishing_namespace = cli.namespace.clone();

  // run the publisher concurrently
  let publisher_monitor = monitor.clone();
  let publisher_task = tokio::spawn(async move {
    publisher::run(publishing_connection, publishing_namespace, metadata_rx, publisher_monitor).await
  });

  // initialize and run the decoder
  let (fragment_tx, frame_rx, decoder_task) = decoder::spawn_decoder(init_segment, monitor.clone());

  // initialize experiment
  let experiment_marker: Option<SharedLoopMarker> = experiment_enabled.then(|| Arc::new(Mutex::new(None)));
  let experiment = experiment_marker.clone().map(ExperimentController::new);

  // start analyzer
  let analysis_monitor = monitor.clone();
  let analysis_task = tokio::task::spawn_blocking(move || { analysis::runner::run(frame_rx, metadata_tx, manager, controller, &analysis_monitor, experiment)});

  //subscribe to the video track
  let mut config = SubscribeConfig::for_video(cli.namespace, cli.track_name, cli.delivery_mode, cli.duration);

  if experiment_enabled {
    config.extra_track = Some(("experiment".to_string(), 128));
  }

  let subscription_result = moq::subscriber::run(connection, config, fragment_tx, monitor.clone(), experiment_marker).await;

  // Wait for the decoder to finish processing remaining video fragments
  let decoder_result = decoder_task.await?;

  // Wait for the analyzer to finish processing remaining decoded frames
  let analysis_result = analysis_task.await?;

  // Wait for the publisher to finish sending remaining filter metadata
  let publisher_result = publisher_task.await?;

  // stop reporting to info
  reporting_task.abort();
  let _ = reporting_task.await;

  // output the last measurement
  let report = monitor.lock().unwrap().report();
  info!("Final {}", report);

  // Check for errors
  subscription_result?;
  decoder_result?;
  analysis_result?;
  publisher_result?;

  Ok(())
}

fn init_logging() {
  let env_filter = EnvFilter::builder()
      .with_default_directive(LevelFilter::INFO.into())
      .from_env_lossy();

  tracing_subscriber::fmt()
      .with_target(true)
      .with_level(true)
      .with_env_filter(env_filter)
      .init();
}