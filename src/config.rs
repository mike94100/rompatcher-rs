use clap::{Args, ArgGroup, Subcommand};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Top-level configuration structure, matching config.toml
#[derive(Debug, Deserialize, Clone)]
struct ConfigFile {
    roms_path: Option<PathBuf>,
    data_path: Option<PathBuf>,
    db_path: Option<PathBuf>,
    web: Option<ConfigWebFile>,
    output: Option<ConfigOutputFile>,
    patch: Option<HashMap<String, ConfigPatchEntry>>,
}

/// Web server configuration
#[derive(Debug, Deserialize, Clone)]
struct ConfigWebFile {
    port: Option<u16>,
}

/// File output configuration
#[derive(Debug, Deserialize, Clone)]
struct ConfigOutputFile {
    saveonserver: Option<bool>,
    downloadlocal: Option<bool>,
    compress: Option<String>,
}

/// Patch link to ROM entry
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ConfigPatchEntry {
    pub file: String,
    pub hash: String,
}

// Application configuration
#[derive(Debug, Clone)]
pub struct Config {
    pub roms_path: PathBuf,
    pub data_path: PathBuf,
    pub db_path: PathBuf,
    pub port: u16,
    pub saveonserver: bool,
    pub downloadlocal: bool,
    pub compress: Option<String>,
    pub patches: HashMap<String, ConfigPatchEntry>,
}

/// CLI flags
#[derive(Debug, Clone, clap::Parser)]
#[command(name = "rompatcher", about = "ROM patching utility")]
pub struct ConfigCli {
    /// Path to the ROMs directory
    #[arg(long, value_name = "PATH", global = true)]
    pub roms_path: Option<PathBuf>,
    /// Path to the data directory (patched ROMs, etc.)
    #[arg(long, value_name = "PATH", global = true)]
    pub data_path: Option<PathBuf>,
    /// Path to the database directory
    #[arg(long, value_name = "PATH", global = true)]
    pub db_path: Option<PathBuf>,
    /// Path to a config.toml file (uses default location if not set)
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,
    /// HTTP server port
    #[arg(long, short = 'P', value_name = "PORT", global = true)]
    pub port: Option<u16>,
    /// Save patched ROMs on the server instead of downloading
    #[arg(long, global = true)]
    pub output_saveonserver: Option<bool>,
    /// Download patched ROMs by default
    #[arg(long, global = true)]
    pub output_downloadlocal: Option<bool>,
    /// Compression format for patched ROMs (e.g. "zip")
    #[arg(long, global = true)]
    pub output_compress: Option<String>,
    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

#[derive(Debug, Clone, Subcommand)]
pub enum CliCommand {
    /// Scan the ROMs directory and update the database
    Scan,

    /// List all ROMs in the database
    List,

    /// Apply a patch to a ROM
    ///
    /// -H / --rom-hash or -r / --rom-path must be provided unless using a
    /// patch file that provides the source hash.
    /// 
    /// The patch is applied and written to the output path,
    /// or a generated filename if --output is omitted.
    #[command(group = ArgGroup::new("source").required(false).args(["rom_hash", "rom_path"]))]
    Patch(PatchArgs),

    /// Start the HTTP server
    Serve,
}

/// Arguments for the `patch` subcommand.
#[derive(Args, Debug, Clone)]
pub struct PatchArgs {
    /// CRC32, MD5, or SHA-1 hash of the source ROM to look up in the
    /// database.
    ///
    /// Mutually exclusive with -r / --rom-path.
    #[arg(short = 'H', long, value_name = "HASH")]
    pub rom_hash: Option<String>,

    /// Path to the source ROM file on disk
    ///
    /// Mutually exclusive with -H / --rom-hash.
    #[arg(short = 'r', long, value_name = "PATH")]
    pub rom_path: Option<PathBuf>,

    /// Path to the patch file to apply
    #[arg(short = 'p', long = "patch", value_name = "FILE")]
    pub patch: PathBuf,

    /// Output filename for the patched ROM
    /// 
    /// default: <rom-name>-patched.<ext>
    #[arg(short = 'o', long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Compress the output ROM into a zip archive
    #[arg(short = 'z', long)]
    pub zip: bool,
}

/// Configuration loading
///
/// Defaults -> config.toml → CLI → Env Vars
impl Config {
    /// Build final Config, merge defaults -> config.toml → CLI → Env Vars
    pub fn load(cli: &ConfigCli) -> Self {
        let config_file = Self::load_config_file(cli);

        // Defaults
        let roms_path = PathBuf::from("./roms");
        let data_path = PathBuf::from("./data");
        let db_path = PathBuf::from("./db");
        let port = 3000;
        let saveonserver = false;
        let downloadlocal = true;
        let compress: Option<String> = None;

        // config.toml
        let (roms_path, data_path, db_path, port, saveonserver, downloadlocal, compress, patches) =
            Self::apply_config_file(
                config_file,
                roms_path,
                data_path,
                db_path,
                port,
                saveonserver,
                downloadlocal,
                compress,
            );

        // CLI flags
        let (roms_path, data_path, db_path, port, saveonserver, downloadlocal, compress) =
            Self::apply_cli(
                cli,
                roms_path,
                data_path,
                db_path,
                port,
                saveonserver,
                downloadlocal,
                compress,
            );

        // Env Vars
        let (port, saveonserver, downloadlocal, compress) = Self::apply_env(
            port,
            saveonserver,
            downloadlocal,
            compress,
        );

        Self {
            roms_path,
            data_path,
            db_path,
            port,
            saveonserver,
            downloadlocal,
            compress,
            patches,
        }
    }

    /// Apply config.toml values
    fn apply_config_file(
        config_file: Option<ConfigFile>,
        mut roms_path: PathBuf,
        mut data_path: PathBuf,
        mut db_path: PathBuf,
        mut port: u16,
        mut saveonserver: bool,
        mut downloadlocal: bool,
        mut compress: Option<String>,
    ) -> (PathBuf, PathBuf, PathBuf, u16, bool, bool, Option<String>, HashMap<String, ConfigPatchEntry>) {
        let patches = config_file
            .as_ref()
            .and_then(|c| c.patch.clone())
            .unwrap_or_default();

        if let Some(ref cfg) = config_file {
            if let Some(p) = &cfg.roms_path {
                roms_path = p.clone();
            }
            if let Some(p) = &cfg.data_path {
                data_path = p.clone();
            }
            if let Some(p) = &cfg.db_path {
                db_path = p.clone();
            }
            if let Some(ref web) = cfg.web {
                if let Some(v) = web.port {
                    port = v;
                }
            }
            if let Some(ref out) = cfg.output {
                if let Some(v) = out.saveonserver {
                    saveonserver = v;
                }
                if let Some(v) = out.downloadlocal {
                    downloadlocal = v;
                }
                if let Some(v) = &out.compress {
                    if !v.is_empty() {
                        compress = Some(v.clone());
                    }
                }
            }
        }

        (roms_path, data_path, db_path, port, saveonserver, downloadlocal, compress, patches)
    }

    // Apply CLI Flag values
    fn apply_cli(
        cli: &ConfigCli,
        roms_path: PathBuf,
        data_path: PathBuf,
        db_path: PathBuf,
        port: u16,
        saveonserver: bool,
        downloadlocal: bool,
        compress: Option<String>,
    ) -> (PathBuf, PathBuf, PathBuf, u16, bool, bool, Option<String>) {
        let roms_path = cli.roms_path.clone().unwrap_or(roms_path);
        let data_path = cli.data_path.clone().unwrap_or(data_path);
        let db_path = cli.db_path.clone().unwrap_or(db_path);
        let port = cli.port.unwrap_or(port);
        let saveonserver = cli.output_saveonserver.unwrap_or(saveonserver);
        let downloadlocal = cli.output_downloadlocal.unwrap_or(downloadlocal);
        let compress = cli.output_compress.clone().or(compress);
        (roms_path, data_path, db_path, port, saveonserver, downloadlocal, compress)
    }

    // Apply Env Var values
    fn apply_env(
        port: u16,
        saveonserver: bool,
        downloadlocal: bool,
        compress: Option<String>,
    ) -> (u16, bool, bool, Option<String>) {
        let port = std::env::var("PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(port);

        let saveonserver = match std::env::var("OUTPUT_SAVEONSERVER") {
            Ok(v) if v == "true" => true,
            Ok(v) if v == "false" => false,
            _ => saveonserver,
        };

        let downloadlocal = match std::env::var("OUTPUT_DOWNLOADLOCAL") {
            Ok(v) if v == "true" => true,
            Ok(v) if v == "false" => false,
            _ => downloadlocal,
        };

        let compress = match std::env::var("OUTPUT_COMPRESS") {
            Ok(v) if !v.is_empty() => Some(v),
            _ => compress,
        };

        (port, saveonserver, downloadlocal, compress)
    }

    // ── Config file discovery ────────────────────────────────────────

    /// Config.toml loading in the following order:
    ///   1. The `--config` CLI flag
    ///   2. `$XDG_CONFIG_HOME/rompatcher/config.toml` (or `~/.config/rompatcher/config.toml`)
    ///   3. `./data/config.toml`
    fn load_config_file(cli: &ConfigCli) -> Option<ConfigFile> {
        // Check explicit --config path first
        if let Some(path) = &cli.config {
            let data = std::fs::read_to_string(path).ok()?;
            return toml::from_str(&data).ok();
        }

        // Check XDG config dir
        if let Some(config_dir) = dirs::config_dir() {
            let path = config_dir.join("rompatcher").join("config.toml");
            if let Ok(data) = std::fs::read_to_string(&path) {
                if let Ok(cfg) = toml::from_str(&data) {
                    return Some(cfg);
                }
            }
        }

        // Check ./data/config.toml
        let path = PathBuf::from("./data/config.toml");
        if let Ok(data) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str(&data) {
                return Some(cfg);
            }
        }

        None
    }
}