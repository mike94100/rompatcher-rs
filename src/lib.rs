pub mod api;
pub mod archive;
pub mod config;
pub mod db;
pub mod logging;
pub mod models;
pub mod scanner;

pub mod patch;

#[derive(Clone)]
pub struct AppState {
    pub db: sled::Db,
    pub roms_path: std::path::PathBuf,
    pub cfg: crate::config::Config,
}

/// Initialize database and handle errors for CLI/Server startup
pub fn db_init(db_path: &std::path::Path) -> sled::Db {
    match db::init(db_path) {
        Ok(db) => db,
        Err(e) => {
            eprintln!(
                "Error: Failed to initialize database at '{}': {}",
                db_path.display(),
                e,
            );
            std::process::exit(1);
        }
    }
}
