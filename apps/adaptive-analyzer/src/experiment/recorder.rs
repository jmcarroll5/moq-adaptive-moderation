use std::fmt::Arguments;
use std::sync::OnceLock;
use std::time::Instant;
use tracing::info;

static ORIGIN: OnceLock<Instant> = OnceLock::new();

pub fn initialize() {
    ORIGIN.get_or_init(Instant::now);
}

pub fn event(at: Instant, data: Arguments<'_>) {
    if let Some(origin) = ORIGIN.get() {
        let elapsed_ms = at.duration_since(*origin).as_secs_f64() * 1000.0;

        info!(target: "experiment_data", "EXP,{:.3},{}", elapsed_ms, data);
    }
}