use crate::models::{HashType, RomMetadata};
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum DbError {
    #[error("Sled error: {0}")]
    Sled(#[from] sled::Error),
    #[error("Serialization error: {0}")]
    Serialization(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ROM not found for hash: {0}")]
    NotFound(String),
}

/// Initialize the Sled database
pub fn init(data_path: &Path) -> Result<sled::Db, DbError> {
    let db_path = data_path.join("roms.db");
    fs::create_dir_all(data_path)?;

    let db = sled::open(&db_path)?;

    // Create trees for each hash type if they don't exist
    db.open_tree("crc32")?;
    db.open_tree("md5")?;
    db.open_tree("sha1")?;

    tracing::info!("Database initialized at {:?}", db_path);

    Ok(db)
}

/// Get a ROM by its hash
pub fn get_rom(db: &sled::Db, hash: &str) -> Result<RomMetadata, DbError> {
    let hash_type = HashType::from_hash_str(hash).ok_or_else(|| {
        DbError::Serialization(format!("Could not infer hash type for '{}'", hash))
    })?;

    let tree_name = match hash_type {
        HashType::CRC32 => "crc32",
        HashType::MD5 => "md5",
        HashType::SHA1 => "sha1",
    };

    let tree = db.open_tree(tree_name)?;

    if let Some(data) = tree.get(hash)? {
        deserialize_rom(&data)
    } else {
        Err(DbError::NotFound(hash.to_string()))
    }
}

/// Store a ROM's metadata
pub fn put_rom(db: &sled::Db, metadata: &RomMetadata) -> Result<(), DbError> {
    // Store in all three trees for fast lookup by any hash type
    let crc32_tree = db.open_tree("crc32")?;
    let md5_tree = db.open_tree("md5")?;
    let sha1_tree = db.open_tree("sha1")?;

    let data = serialize_rom(metadata)?;

    // Store with lowercase hex strings as keys
    crc32_tree.insert(format!("{:08x}", metadata.crc32), &*data)?;
    md5_tree.insert(metadata.md5.to_lowercase(), &*data)?;
    sha1_tree.insert(metadata.sha1.to_lowercase(), &*data)?;

    Ok(())
}

/// Remove a ROM from the database
pub fn remove_rom(db: &sled::Db, hash: &str) -> Result<(), DbError> {
    // First get the metadata to remove from all trees
    let metadata = get_rom(db, hash)?;

    let crc32_tree = db.open_tree("crc32")?;
    let md5_tree = db.open_tree("md5")?;
    let sha1_tree = db.open_tree("sha1")?;

    crc32_tree.remove(format!("{:08x}", metadata.crc32))?;
    md5_tree.remove(metadata.md5.to_lowercase())?;
    sha1_tree.remove(metadata.sha1.to_lowercase())?;

    Ok(())
}

/// Get all ROMs
pub fn get_all_roms(db: &sled::Db) -> Result<Vec<RomMetadata>, DbError> {
    let tree = db.open_tree("md5")?;
    let mut roms = Vec::new();

    for result in tree.iter() {
        let (_, data) = result?;
        match deserialize_rom(&data) {
            Ok(metadata) => roms.push(metadata),
            Err(e) => {
                tracing::warn!("Skipping corrupted ROM entry: {}", e);
            }
        }
    }

    Ok(roms)
}

use rkyv::rancor;

/// Serialize RomMetadata using rkyv
fn serialize_rom(metadata: &RomMetadata) -> Result<Vec<u8>, DbError> {
    let stored = metadata.to_stored();
    let bytes = rkyv::to_bytes::<rancor::Error>(&stored)
        .map_err(|e| DbError::Serialization(e.to_string()))?;
    Ok(bytes.as_slice().to_vec())
}

/// Deserialize RomMetadata using rkyv
fn deserialize_rom(data: &[u8]) -> Result<RomMetadata, DbError> {
    let archived = rkyv::from_bytes::<crate::models::StoredRomMetadata, rancor::Error>(data)
        .map_err(|e| DbError::Serialization(e.to_string()))?;
    Ok(RomMetadata::from_stored(&archived))
}
