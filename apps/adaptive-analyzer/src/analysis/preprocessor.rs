use anyhow::{Context, Result, ensure};
use ffmpeg_next as ffmpeg;
use ffmpeg::software::scaling::{context::Context as ScalingContext, flag::Flags};
use ffmpeg::util::frame::video::Video;
use std::time::Instant;
use tracing::info;

use crate::media::frame::{DecodedFrame, PreparedFrame, Letterbox};

const NORMALIZATION_SCALE: f32 = 1.0 / 255.0;

pub struct Preprocessor {
    scaler: Option<ScalingContext>,
    rgb_frame: Video,
    input: Vec<f32>,

}

impl Preprocessor {
    pub fn new() -> Self {
        Self {
            scaler: None,
            rgb_frame: Video::empty(),
            input: Vec::new(),
        }
    }

    /// Prepares a decoded video frame for model inference.
    pub fn prepare(&mut self, frame: DecodedFrame, input_size: usize) -> Result<PreparedFrame<'_>> {
        let source_width = frame.frame.width();
        let source_height = frame.frame.height();
        let source_format = frame.frame.format();

        ensure!(source_width > 0 && source_height > 0 && input_size > 0, "Invalid image dimensions");

        // resized dimensions
        let size = u32::try_from(input_size)?;
        let scale = (size as f32 / source_width as f32).min(size as f32 / source_height as f32);

        let resized_width = ((source_width as f32 * scale).round() as u32).clamp(1, size);
        let resized_height = ((source_height as f32 * scale).round() as u32).clamp(1, size);

        // letterbox padding
        let pad_x = (size - resized_width) / 2;
        let pad_y = (size - resized_height) / 2;

        // Check if the scaling context needs to be recreated
        let needs_scaler = match &self.scaler {
            Some(scaler) => {
                scaler.input().format != source_format
                    || scaler.input().width != source_width
                    || scaler.input().height != source_height
                    || scaler.output().width != resized_width
                    || scaler.output().height != resized_height
            }
            None => true,
        };

        // Create or update the scaling context
        if needs_scaler {
            let context = ScalingContext::get(
                source_format,
                source_width,
                source_height,
                ffmpeg::format::Pixel::RGB24,
                resized_width,
                resized_height,
                Flags::FAST_BILINEAR,
            )
                .context("Failed to initialize scaling context")?;

            self.scaler = Some(context);
            self.rgb_frame = Video::empty();
            self.input.clear();
        }

        let start = Instant::now();

        // Resize and convert the decoded frame to RGB24
        self.scaler.as_mut()
            .context("Scaling context not initialized")?
            .run(&frame.frame, &mut self.rgb_frame)
            .context("Failed to resize and convert frame to RGB24")?;

        let scaling_ms = start.elapsed().as_secs_f64() * 1000.0;

        // Access RGB pixel data and row stride
        let pixels = self.rgb_frame.data(0);
        let stride = self.rgb_frame.stride(0);

        // Calculate tensor size
        let area = input_size.checked_mul(input_size).context("Invalid input area")?;
        let input_length = area.checked_mul(3).context("Invalid tensor size")?;

        let start = Instant::now();
        // Initialize tensor with gray padding
        if self.input.len() != input_length {
            self.input.clear();
            self.input.resize(input_length, 114.0 / 255.0);
        }
        let initialization_ms = start.elapsed().as_secs_f64() * 1000.0;

        let start = Instant::now();
        // Normalize pixel values and convert HWC to CHW
        for y in 0..resized_height as usize {
            let pixel_row = y * stride;
            let input_row = (y + pad_y as usize) * input_size + pad_x as usize;

            for x in 0..resized_width as usize {
                let pixel_index = pixel_row + x * 3;
                let input_index = input_row + x;

                self.input[input_index] = pixels[pixel_index] as f32 * NORMALIZATION_SCALE;
                self.input[area + input_index] = pixels[pixel_index + 1] as f32 * NORMALIZATION_SCALE;
                self.input[2 * area + input_index] = pixels[pixel_index + 2] as f32 * NORMALIZATION_SCALE;
            }
        }
        let normalization_ms = start.elapsed().as_secs_f64() * 1000.0;

        info!("Preprocessing timing: scaling={:.2}ms, allocation={:.2}ms, normalization={:.2}ms",
            scaling_ms, initialization_ms, normalization_ms
            );

        Ok(PreparedFrame {
            source: frame.source,
            pts_us: frame.pts_us,
            letterbox: Letterbox {
                source_width,
                source_height,
                input_width: size,
                input_height: size,
                scale,
                pad_x,
                pad_y,
            },
            input: &self.input,
        })
    }
}
