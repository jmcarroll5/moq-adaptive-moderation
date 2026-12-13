use serde::Deserialize;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopMarker {
    pub loop_number: u64,
    pub start_pts_us: i64,
}

pub type SharedLoopMarker = Arc<Mutex<Option<LoopMarker>>>;