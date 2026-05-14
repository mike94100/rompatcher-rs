use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Supported ROM file extensions
pub const ROM_EXTENSIONS: &[&str] = &[
    ".nes", ".snes", ".sfc", ".gba", ".gbc", ".gb", ".n64", ".z64", ".v64", ".nds", ".3ds", ".cia",
    ".wbfs", ".iso", ".bin", ".cue", ".a26", ".lnx", ".jag", ".smc", ".fig", ".swc", ".md", ".gen",
    ".smd", ".pce", ".ngp", ".ngc", ".ws", ".wsc", ".vb",
];

/// Supported patch file extensions
pub const PATCH_EXTENSIONS: &[&str] = &[".ips", ".ups", ".bps", ".xdelta", ".vcdiff"];

/// Supported archive extensions
pub const ARCHIVE_EXTENSIONS: &[&str] = &[".zip"];

/// Metadata for a ROM file stored in the database
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RomMetadata {
    /// File path relative to the ROMs directory
    pub path: PathBuf,
    // Whether the file is an archive
    pub is_archive: bool,
    // Path inside the archive to the real ROM file
    pub archive_path: PathBuf,
    /// CRC32 hash of the ROM
    pub crc32: u32,
    /// MD5 hash of the ROM
    pub md5: String,
    /// SHA-1 hash of the ROM
    pub sha1: String,
    /// Last modified time
    pub mtime: u64,
    /// File size in bytes
    pub size: u64,
}

impl RomMetadata {
    /// Convert to the archived storage format
    pub fn to_stored(&self) -> StoredRomMetadata {
        StoredRomMetadata {
            path: self.path.to_string_lossy().to_string(),
            is_archive: self.is_archive,
            archive_path: self.archive_path.to_string_lossy().to_string(),
            crc32: self.crc32,
            md5: self.md5.clone(),
            sha1: self.sha1.clone(),
            mtime: self.mtime,
            size: self.size,
        }
    }

    /// Convert from the archived storage format
    pub fn from_stored(stored: &StoredRomMetadata) -> Self {
        Self {
            path: PathBuf::from(&stored.path),
            is_archive: stored.is_archive,
            archive_path: PathBuf::from(&stored.archive_path),
            crc32: stored.crc32,
            md5: stored.md5.clone(),
            sha1: stored.sha1.clone(),
            mtime: stored.mtime,
            size: stored.size,
        }
    }
}

/// Zero-copy archive-friendly serialization format for RomMetadata.
#[derive(Debug, Clone, rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
pub struct StoredRomMetadata {
    pub path: String,
    pub is_archive: bool,
    pub archive_path: String,
    pub crc32: u32,
    pub md5: String,
    pub sha1: String,
    pub mtime: u64,
    pub size: u64,
}

/// Hash type used for ROM identification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
pub enum HashType {
    CRC32,
    MD5,
    SHA1,
}

impl HashType {
    /// Infer the hash type from the length of a hex string
    pub fn from_hash_str(hash: &str) -> Option<Self> {
        let clean = hash.trim_start_matches("0x");
        if !clean.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        match clean.len() {
            8 => Some(HashType::CRC32),
            32 => Some(HashType::MD5),
            40 => Some(HashType::SHA1),
            _ => None,
        }
    }
}

/// Scan result
#[derive(Debug, Serialize)]
pub struct ScanResult {
    /// Total ROMs found
    pub total: usize,
    /// New ROMs added since last scan
    pub added: usize,
    /// ROMs updated (hash changed)
    pub updated: usize,
    /// ROMs removed (file deleted)
    pub removed: usize,
}
