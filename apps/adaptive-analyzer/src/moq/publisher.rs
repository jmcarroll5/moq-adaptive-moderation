use anyhow::{Context, Result};
use bytes::Bytes;
use moqtail::model::common::tuple::{Tuple, TupleField};
use moqtail::model::control::control_message::ControlMessage;
use moqtail::model::control::publish::Publish;
use moqtail::model::common::location::Location;
use moqtail::model::data::constant::{DEFAULT_PUBLISHER_PRIORITY, ObjectForwardingPreference, ObjectStatus};
use moqtail::model::data::object::Object;
use moqtail::model::data::subgroup_header::SubgroupHeader;
use moqtail::model::parameter::message_parameter::MessageParameter;
use moqtail::transport::connection::TransportConnection;
use moqtail::transport::control_stream_handler::ControlStreamHandler;
use moqtail::transport::data_stream_handler::{HeaderInfo, SendDataStream};
use tokio::sync::{mpsc, Mutex};
use tracing::{info, debug};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use crate::monitoring::performance::PerformanceMonitor;
use crate::media::frame::VideoObjectId;
use crate::analysis::filter_metadata::PendingMetadata;
use crate::experiment::recorder;

const TRACK_NAME: &str = "filter";
const TRACK_ALIAS: u64 = 1;
const REQUEST_ID: u64 = 2;
const SUBGROUP_ID: u64 = 0;

/// Represents the current group
struct ActiveGroup {
    group_id: u64,
    stream: SendDataStream,
    previous_object_id: Option<u64>,
}

/// Registers the filter track and publishes metadata from analyzer.
pub async fn run(
    connection: Arc<TransportConnection>,
    namespace: String,
    mut metadata_rx: mpsc::Receiver<PendingMetadata>,
    monitor: Arc<StdMutex<PerformanceMonitor>>,
) -> Result<()> {

    let namespace_tuple = Tuple::from_utf8_path(&namespace);

    let publish = Publish::new(
        REQUEST_ID,
        namespace_tuple,
        TupleField::from_utf8(TRACK_NAME),
        TRACK_ALIAS,
        vec![MessageParameter::Forward { forward: true }],
        vec![],
    );

    // Open a bidirectional stream for the PUBLISH request.
    let (send, recv) = connection.open_bi().await?;
    let mut request_stream = ControlStreamHandler::new(send, recv);

    // Send PUBLISH to the relay.
    request_stream.send(&ControlMessage::Publish(Box::new(publish))).await
        .map_err(|error| anyhow::anyhow!("Failed to publish filter track: {error:?}"))?;

    // Wait for acknowledgement.
    match request_stream.next_message().await {
        Ok(ControlMessage::RequestOk(response)) => {
            response.validate_track_properties(false)
                .map_err(|error| anyhow::anyhow!("Invalid PUBLISH response: {error:?}"))?;
            info!("Filter track published: {namespace}/{TRACK_NAME}");
        }
        Ok(other) => anyhow::bail!("Expected REQUEST_OK for filter track, received {other:?}"),
        Err(error) => anyhow::bail!("Failed waiting for filter PUBLISH response: {error:?}"),
    }


    let mut active_group: Option<ActiveGroup> = None;

    //counter used for simulating slowdown
    // let mut published_count = 0u64;

    // Wait for filter metadata from the analyzer
    while let Some(pending) = metadata_rx.recv().await {
        let publish_start = Instant::now();

        //simulate publisher slowdown
        // if published_count >= 200 && published_count < 400 {
        //     tokio::time::sleep(Duration::from_millis(75)).await;
        // }

        let metadata = pending.metadata;
        let received_at = pending.received_at;

        let group_id = metadata.group_id;
        let object_id = metadata.object_id;

        // Open a new stream when the group changes
        if active_group.as_ref().map(|group| group.group_id) != Some(group_id) {

            // Finish the previous group stream
            if let Some(mut group) = active_group.take() {
                anyhow::ensure!(group_id > group.group_id, "Received out-of-order metadata group");
                group.stream.finish().await?;
            }

            // Open the new group stream
            active_group = Some(ActiveGroup {
                group_id,
                stream: open_group_stream(&connection, group_id).await?,
                previous_object_id: None,
            });
        }

        let group = active_group.as_mut().context("No active filter group")?;

        // Ensure objects are published in increasing order
        if let Some(previous_id) = group.previous_object_id {
            anyhow::ensure!(object_id > previous_id, "Received duplicate or out-of-order metadata object");
        }

        // Serialize and publish metadata
        let payload = serde_json::to_vec(&metadata)?;
        send_metadata_object(&mut group.stream, group_id, object_id, group.previous_object_id, payload).await?;


        let published_at = Instant::now();
        let publishing_time = published_at.duration_since(publish_start);
        let total_latency = received_at.map(|received_at| published_at.duration_since(received_at));

        let source = VideoObjectId { group_id, object_id };
        monitor.lock().unwrap().record_published(source, publishing_time, total_latency);

        recorder::event(published_at, format_args!("PUB,{},{},{:.3}",
           group_id,
           object_id,
           total_latency.map(|d| d.as_secs_f64() * 1000.0).unwrap_or(f64::NAN)));
        //increment counter for simulating slowdown
        // published_count += 1;

        group.previous_object_id = Some(object_id);

        debug!(
            "Published filter metadata: group={}, object={}, action={:?}, detections={}",
            group_id, object_id, metadata.action, metadata.detections.len()
        );
    }

    // Finish the last group
    if let Some(mut group) = active_group.take() {
        group.stream.finish().await?;
    }

    info!("Filter metadata publisher finished");

    Ok(())
}

async fn open_group_stream(
    connection: &TransportConnection,
    group_id: u64,
) -> Result<SendDataStream> {

    // Open a unidirectional stream for the group
    let stream = Arc::new(Mutex::new(connection.open_uni().await?));

    let header = SubgroupHeader::new_fixed_zero_id(
        TRACK_ALIAS,
        group_id,
        Some(DEFAULT_PUBLISHER_PRIORITY),
        true,
        false,
        true,
    );

    let handler = SendDataStream::new(stream, HeaderInfo::Subgroup { header }).await?;
    Ok(handler)
}

async fn send_metadata_object(
    stream: &mut SendDataStream,
    group_id: u64,
    object_id: u64,
    previous_object_id: Option<u64>,
    payload: Vec<u8>,
) -> Result<()> {

    let object = Object {
        track_alias: TRACK_ALIAS,
        location: Location {
            group: group_id,
            object: object_id,
        },
        publisher_priority: DEFAULT_PUBLISHER_PRIORITY,
        forwarding_preference: ObjectForwardingPreference::Subgroup,
        subgroup_id: Some(SUBGROUP_ID),
        status: ObjectStatus::Normal,
        properties: Some(vec![]),
        payload: Some(Bytes::from(payload)),
    };

    stream.send_object(&object, previous_object_id).await?;
    stream.flush().await?;

    Ok(())
}