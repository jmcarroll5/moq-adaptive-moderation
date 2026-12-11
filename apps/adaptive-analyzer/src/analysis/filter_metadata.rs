use std::time::Instant;
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterMetadata {
    pub group_id: u64,
    pub object_id: u64,
    pub pts_us: Option<i64>,
    pub model: String,
    pub category: String,
    pub action: FilterAction,
    pub detections: Vec<DetectionBox>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum FilterAction {
    Normal,
    Dim,
    Blur,
    Block,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectionBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub confidence: f32,
}

pub struct PendingMetadata {
    pub metadata: FilterMetadata,
    pub received_at: Option<Instant>,
}
