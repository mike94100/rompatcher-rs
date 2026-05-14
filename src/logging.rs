use std::path::PathBuf;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

/// Initialize logging with two layers:
/// - Stdout: Human-readable logs
/// - Rolling file (optional): JSON-formatted logs in a local `logs/` directory
pub fn init() -> WorkerGuard {
    let logs_path = PathBuf::from("./logs");

    // Attempt to create the logs directory and set up file logging.
    // If the filesystem is read-only or inaccessible, fall back to stdout-only.
    let file_appender_ok = std::fs::create_dir_all(&logs_path).is_ok();

    if file_appender_ok {
        let file_appender = tracing_appender::rolling::daily(&logs_path, "rompatcher-rs.log");
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

        // Create JSON layer for file
        let json_layer = tracing_subscriber::fmt::layer()
            .with_writer(non_blocking)
            .with_ansi(false)
            .json();

        // Create pretty layer for stdout (no timestamps for clean CLI output)
        let stdout_layer = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stdout)
            .with_ansi(true)
            .without_time();

        // Create env filter
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

        // Initialize subscriber with both file and stdout
        tracing_subscriber::registry()
            .with(filter)
            .with(json_layer)
            .with(stdout_layer)
            .init();

        guard
    } else {
        // Fall back to stdout-only logging
        let stdout_layer = tracing_subscriber::fmt::layer()
            .with_writer(std::io::stdout)
            .with_ansi(true)
            .without_time();

        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

        tracing_subscriber::registry()
            .with(filter)
            .with(stdout_layer)
            .init();

        // Return a dummy guard that does nothing on drop
        let (_, guard) = tracing_appender::non_blocking(std::io::sink());
        guard
    }
}
