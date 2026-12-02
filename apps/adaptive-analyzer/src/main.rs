mod cli;
mod stats;
mod moq;
mod media;
mod analysis;
mod adaptation;
mod models;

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
use analysis::filter_metadata::FilterMetadata;
use crate::media::decoder;

use crate::models::config::MODELS;
use crate::models::manager::ModelManager;

#[tokio::main]
async fn main() -> Result<()> {
  init_logging();

  // start connection
  let cli = Cli::parse();
  info!("Starting adaptive analyzer: server={}, namespace={}, track={}", cli.server, cli.namespace, cli.track_name);
  let connection = MoqConnection::establish(&cli.server, cli.no_cert_validation, cli.transport).await?;

  // initialize model manager
  let manager = tokio::task::spawn_blocking(|| {
    // let configs = [MODELS[0], MODELS[1], MODELS[2]];
    // ModelManager::new(&configs, "yolo26m")
    ModelManager::new(MODELS, "yolo26n")
  }).await??;

  // read catalog
  let init_segment = retrieve_video_init_segment(&connection, &cli.namespace, &cli.track_name).await?;
  info!("Retrieved initialization segment: {} bytes", init_segment.len());

  // Create channel for sending filter metadata from the analyzer to the publisher
  let (metadata_tx, metadata_rx) = mpsc::channel::<FilterMetadata>(32);

  // filter track
  let publishing_connection = connection.connection.clone();
  let publishing_namespace = cli.namespace.clone();

  // run the publisher concurrently
  let publisher_task = tokio::spawn(async move {
    publisher::run(publishing_connection, publishing_namespace, metadata_rx).await
  });

  // initialize and run the decoder
  let (fragment_tx, frame_rx, decoder_task) = decoder::spawn_decoder(init_segment);

  // start analyzer
  let analysis_task = tokio::task::spawn_blocking(move || { analysis::runner::run(frame_rx, metadata_tx, manager)});

  //subscribe to the video track
  let config = SubscribeConfig::for_video(cli.namespace, cli.track_name, cli.delivery_mode, cli.duration);
  let subscription_result = moq::subscriber::run(connection, config, fragment_tx).await;

  // Wait for the decoder to finish processing remaining video fragments
  let decoder_result = decoder_task.await?;

  // Wait for the analyzer to finish processing remaining decoded frames
  let analysis_result = analysis_task.await?;

  // Wait for the publisher to finish sending remaining filter metadata
  let publisher_result = publisher_task.await?;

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