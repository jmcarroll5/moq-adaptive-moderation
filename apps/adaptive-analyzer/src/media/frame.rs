use bytes::Bytes;
use std::time::Instant;

/// An object from MoQ track
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoObjectId {
    pub group_id: u64,
    pub object_id: u64,
}

/// CMAF fragment
#[derive(Debug, Clone)]
pub struct EncodedFragment {
    pub source: VideoObjectId,
    pub payload: Bytes,
    pub received_at: Instant,
}

pub struct DecodedFrame {
    pub source: Option<VideoObjectId>,
    pub pts_us: Option<i64>,
    pub received_at: Option<Instant>,
    pub decoded_at: Instant,
    pub frame: ffmpeg_next::util::frame::video::Video,
}

pub struct PreparedFrame<'a> {
    pub source: Option<VideoObjectId>,
    pub pts_us: Option<i64>,
    pub letterbox: Letterbox,
    pub input: &'a [f32],
}

#[derive(Debug, Clone, Copy)]
pub struct Letterbox {
    pub source_width: u32,
    pub source_height: u32,
    pub input_width: u32,
    pub input_height: u32,
    pub scale: f32,
    pub pad_x: u32,
    pub pad_y: u32,
}