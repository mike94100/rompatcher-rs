use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
};
use std::net::SocketAddr;
use std::path::PathBuf;

use clap::Parser;
use tower_http::services::ServeDir;

use ::rompatcher_rs::{AppState, api, archive, config, db, db_init, logging, patch, scanner};

#[tokio::main]
async fn main() {
    // Parse CLI arguments
    let cli = config::ConfigCli::parse();

    // Initialize logging
    let _guard = logging::init();

    // Build final configuration from CLI + config file
    let cfg = config::Config::load(&cli);

    // Determine which subcommand to run (default to Serve)
    let command = cli.command.unwrap_or(config::CliCommand::Serve);

    match command {
        config::CliCommand::Scan => {
            let db = db_init(&cfg.db_path);
            tracing::info!("Scanning ROMs directory: {:?}", cfg.roms_path);
            match scanner::scan(&db, &cfg.roms_path) {
                Ok(result) => {
                    tracing::info!(
                        "Scan complete total={} added={} updated={} removed={}",
                        result.total,
                        result.added,
                        result.updated,
                        result.removed
                    );
                }
                Err(e) => {
                    tracing::error!("Scan failed: {}", e);
                    std::process::exit(1);
                }
            }
        }

        config::CliCommand::List => {
            let db = db_init(&cfg.db_path);
            match db::get_all_roms(&db) {
                Ok(roms) => {
                    if roms.is_empty() {
                        tracing::warn!("No ROMs in database.");
                    } else {
                        println!("ROMs ({} total):", roms.len());
                        for rom in &roms {
                            println!("{}", rom.path.display());
                            if rom.is_archive {
                                println!("  archive_path={}", rom.archive_path.display());
                            }
                            println!("  crc32={:08x}", rom.crc32);
                            println!("  md5={}", rom.md5);
                            println!("  sha-1={}", rom.sha1);
                            println!("  size={}", rom.size);
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("Failed to list ROMs: {}", e);
                    std::process::exit(1);
                }
            }
        }

        config::CliCommand::Patch(args) => {
            let hash = args.rom_hash;
            let patch = args.patch;
            let output = args.output;
            let zip = args.zip;
            let db = db_init(&cfg.db_path);
            let patch_data = match std::fs::read(&patch) {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!("Failed to read patch file {:?}: {}", patch, e);
                    std::process::exit(1);
                }
            };

            // Detect patch format
            let format = match patch::detect_format(&patch_data) {
                Ok(fmt) => fmt,
                Err(e) => {
                    tracing::error!("Failed to detect patch format {:?}: {}", patch, e);
                    std::process::exit(1);
                }
            };

            // Resolve hash
            let resolved_hash = match hash {
                Some(h) => h,
                None => match patch::get_source_crc32(&patch_data) {
                    Ok(crc) => format!("{:08x}", crc),
                    Err(_) => {
                        tracing::error!(
                            "This patch format ({}) requires providing a ROM hash",
                            format
                        );
                        std::process::exit(1);
                    }
                },
            };

            // Look up the ROM
            let metadata = match db::get_rom(&db, &resolved_hash) {
                Ok(m) => m,
                Err(e) => {
                    tracing::error!("ROM lookup failed for {}: {}", resolved_hash, e);
                    std::process::exit(1);
                }
            };

            // Read the ROM file (handles archives)
            let input_data = match scanner::read_rom_data(&cfg.roms_path, &metadata) {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!("Failed to read ROM data for {:?}: {}", metadata.path, e);
                    std::process::exit(1);
                }
            };

            // Apply the patch
            tracing::info!("Applying patch={:?} rom={:?}", patch, metadata.path);
            let output_data = match patch::apply_patch_bytes(&patch_data, &input_data) {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!("Patch failed: {}", e);
                    std::process::exit(1);
                }
            };

            // Determine proper ROM extension
            let rom_ext = if metadata.is_archive {
                metadata.archive_path.extension()
            } else {
                metadata.path.extension()
            }
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();

            // Determine output filename (base name without extension)
            let output_base = if let Some(ref out) = output {
                out.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| out.to_string_lossy().to_string())
            } else {
                let stem = metadata
                    .path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "patched".to_string());
                format!("{}-patched", stem)
            };

            // Check if we need to ZIP the output
            let (final_data, final_path) = if zip {
                let rom_filename_inside = format!("{}{}", output_base, rom_ext);
                let mut zip_path = output
                    .clone()
                    .unwrap_or_else(|| PathBuf::from(&output_base));
                zip_path.set_extension("zip");

                match archive::zip::create(&rom_filename_inside, &output_data) {
                    Ok(z) => (z, zip_path),
                    Err(e) => {
                        tracing::error!("Failed to create ZIP: {}", e);
                        let mut fallback_path = PathBuf::from(&output_base);
                        fallback_path.set_extension(rom_ext.trim_start_matches('.'));
                        (output_data, fallback_path)
                    }
                }
            } else {
                let mut out_path = output.unwrap_or_else(|| PathBuf::from(&output_base));
                if out_path.extension().is_none() {
                    out_path.set_extension(rom_ext.trim_start_matches('.'));
                }
                (output_data, out_path)
            };

            // Write output
            match std::fs::write(&final_path, &final_data) {
                Ok(_) => {
                    tracing::info!("Patched ROM saved to: {}", final_path.display());
                }
                Err(e) => {
                    tracing::error!("Failed to write output {:?}: {}", final_path, e);
                    std::process::exit(1);
                }
            }
        }

        config::CliCommand::Serve => {
            tracing::info!("Starting rompatcher-rs server");
            tracing::info!("ROMs path: {:?}", cfg.roms_path);
            tracing::info!("Data path: {:?}", cfg.data_path);
            tracing::info!("DB path: {:?}", cfg.db_path);
            tracing::info!("Port: {}", cfg.port);
            tracing::info!("Default Save on Server: {}", cfg.saveonserver);
            tracing::info!("Default Download: {}", cfg.downloadlocal);
            tracing::info!("Default Compress: {:?}", cfg.compress);
            let db = db_init(&cfg.db_path);

            // Build state
            let state = AppState {
                db,
                roms_path: cfg.roms_path.clone(),
                cfg: cfg.clone(),
            };

            // Build router
            let app = Router::new()
                .route("/api/config", get(api::ui_config))
                .route("/health", get(api::health))
                .route("/api/patch", post(api::patch))
                .route("/api/roms", get(api::list_roms))
                .route("/api/scan", post(api::scan))
                .route("/api/rom/lookup", post(api::lookup_rom))
                .route("/api/rom", delete(api::delete_rom))
                // Increase limit to 256 MiB for large patches
                .layer(DefaultBodyLimit::max(256 * 1024 * 1024))
                .fallback_service(ServeDir::new("ui"))
                .with_state(state);

            let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));
            let listener = match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => l,
                Err(e) => {
                    tracing::error!("Failed to bind to {}: {}", addr, e);
                    std::process::exit(1);
                }
            };

            tracing::info!("Listening on {}", addr);
            if let Err(e) = axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
            {
                tracing::error!("Server error: {}", e);
                std::process::exit(1);
            }
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("Received Ctrl+C"),
        _ = terminate => tracing::info!("Received SIGTERM"),
    }

    tracing::info!("Shutting down gracefully...");
}
