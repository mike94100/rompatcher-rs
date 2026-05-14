use crate::db::{self, DbError};
use crate::models::{ROM_EXTENSIONS, ScanResult};
use crc32fast::Hasher as Crc32Hasher;
use md5::{Digest as Md5Digest, Md5};
use sha1::Sha1;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

/// Scan the ROMs directory and update the database
pub fn scan(db: &sled::Db, roms_path: &Path) -> Result<ScanResult, DbError> {
    let mut result = ScanResult {
        total: 0,
        added: 0,
        updated: 0,
        removed: 0,
    };

    // Get existing ROMs from database
    let existing_roms = db::get_all_roms(db)?;
    let mut existing_paths: std::collections::HashSet<PathBuf> =
        existing_roms.iter().map(|r| r.path.clone()).collect();

    // Walk the ROMs directory
    for entry in WalkDir::new(roms_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();

        // Skip directories
        if path.is_dir() {
            continue;
        }

        // Skip non-ROM files
        if let Some(ext) = path.extension() {
            let ext = ext.to_string_lossy().to_lowercase();
            if !&[
                ".nes", ".snes", ".sfc", ".gba", ".gbc", ".gb", ".n64", ".z64", ".v64", ".nds",
                ".3ds", ".cia", ".wbfs", ".iso", ".bin", ".cue", ".a26", ".lnx", ".jag", ".smc",
                ".fig", ".swc", ".md", ".gen", ".smd", ".pce", ".ngp", ".ngc", ".ws", ".wsc",
                ".vb",
            ]
            .contains(&ext.as_str())
            {
                continue;
            }
        } else {
            continue;
        }

        // Get relative path
        let relative_path = path.strip_prefix(roms_path).unwrap_or(path).to_path_buf();

        // Check if we need to re-hash (smart invalidation)
        let should_hash =
            if let Some(existing) = existing_roms.iter().find(|r| r.path == relative_path) {
                let metadata = fs::metadata(path).ok();
                if let Some(m) = metadata {
                    let mtime = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    mtime != existing.mtime
                } else {
                    true
                }
            } else {
                true // New file
            };

        if should_hash {
            tracing::debug!("Hashing {:?}", path);
            match hash_file(path) {
                Ok((crc32, md5, sha1, size, is_archive, archive_path)) => {
                    let mtime = fs::metadata(path)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);

                    let metadata = crate::models::RomMetadata {
                        path: relative_path.clone(),
                        is_archive,
                        archive_path,
                        crc32,
                        md5,
                        sha1,
                        mtime,
                        size,
                    };

                    let is_new = !existing_paths.contains(&relative_path);

                    db::put_rom(db, &metadata)?;

                    if is_new {
                        result.added += 1;
                    } else {
                        result.updated += 1;
                    }

                    existing_paths.remove(&relative_path);
                    tracing::info!("Hashed {:?}", path);
                }
                Err(e) => {
                    tracing::warn!("Failed to hash file {:?}: {}", path, e);
                }
            }
        }

        result.total += 1;
    }

    // Find removed ROMs
    result.removed = existing_paths.len();

    tracing::info!(
        "Scan complete: {} total, {} added, {} updated, {} removed",
        result.total,
        result.added,
        result.updated,
        result.removed
    );

    Ok(result)
}

/// Hash a file (including files inside ZIP archives), with a 30-second timeout.
fn hash_file(path: &Path) -> io::Result<(u32, String, String, u64, bool, PathBuf)> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let is_zip = extension == "zip";
    let path_str = path.display().to_string();
    let owned = path.to_owned();

    let (tx, rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let result = if is_zip {
            hash_zip_contents(&owned)
        } else {
            let file = match File::open(&owned) {
                Ok(f) => f,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let size = match file.metadata() {
                Ok(m) => m.len(),
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let mut reader = BufReader::new(file);
            let (crc32, md5, sha1, _) = match hash_reader(&mut reader) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            Ok((crc32, md5, sha1, size, false, PathBuf::new()))
        };
        let _ = tx.send(result);
    });

    match rx.recv_timeout(std::time::Duration::from_secs(30)) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("hashing timed out after 30s: {}", path_str),
        )),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::new(
            io::ErrorKind::Other,
            format!("hashing thread panicked for: {}", path_str),
        )),
    }
}

/// Check if a filename (lowercased) looks like a ROM
fn is_rom_filename(name: &str) -> bool {
    for ext in ROM_EXTENSIONS {
        if name.ends_with(ext) {
            return true;
        }
    }
    false
}

/// Hash the contents of a ZIP file (first ROM found inside).
fn hash_zip_contents(path: &Path) -> io::Result<(u32, String, String, u64, bool, PathBuf)> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;

    let archive_len = archive.len();
    let mut last_fallback_index = None;

    for i in 0..archive_len {
        let file = match archive.by_index(i) {
            Ok(f) => f,
            Err(_) => continue,
        };

        if !file.is_file() {
            continue;
        }

        let original_name = file.name().to_owned();
        let lower_name = original_name.to_lowercase();

        // Skip readmes, nfo files, text files
        if lower_name.contains("readme") || lower_name.contains("nfo") {
            continue;
        }

        let rom_ext = is_rom_filename(&lower_name);

        if rom_ext {
            // Check if it's likely a text/readme disguised with a ROM extension
            if lower_name.contains("readme")
                || lower_name.contains("nfo")
                || lower_name.contains("txt")
            {
                continue;
            }
            let size = file.size();
            let mut reader = file;
            let (crc32, md5, sha1, _) = hash_reader(&mut reader)?;
            let archive_path = PathBuf::from(original_name);
            return Ok((crc32, md5, sha1, size, true, archive_path));
        }

        // Track the last non-trash file as a fallback
        let is_trash = lower_name.ends_with(".txt")
            || lower_name.ends_with(".html")
            || lower_name.ends_with(".htm")
            || lower_name.ends_with(".url")
            || lower_name.ends_with(".nfo")
            || lower_name.ends_with(".diz")
            || lower_name.ends_with(".jpg")
            || lower_name.ends_with(".png")
            || lower_name.ends_with(".gif")
            || lower_name.ends_with(".bmp");
        if !is_trash {
            // Store original name for path preservation
            last_fallback_index = Some((i, original_name.to_owned()));
        }
    }

    // Fallback: use the best entry we found
    if let Some((idx, name)) = last_fallback_index {
        let file = archive.by_index(idx)?;
        let size = file.size();
        let mut reader = file;
        let (crc32, md5, sha1, _) = hash_reader(&mut reader)?;
        let archive_path = PathBuf::from(name);
        return Ok((crc32, md5, sha1, size, true, archive_path));
    }

    // Last resort: use the very last entry regardless
    if archive_len > 0 {
        let file = archive.by_index(archive_len - 1)?;
        let original_name = file.name().to_owned();
        let size = file.size();
        let mut reader = file;
        let (crc32, md5, sha1, _) = hash_reader(&mut reader)?;
        let archive_path = PathBuf::from(original_name);
        return Ok((crc32, md5, sha1, size, true, archive_path));
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "No ROM found in ZIP",
    ))
}

/// Hash contents from a reader
fn hash_reader<R: Read>(reader: &mut R) -> io::Result<(u32, String, String, u64)> {
    let mut crc32 = Crc32Hasher::new();
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();

    let mut buffer = [0u8; 8192];
    let mut total_size = 0u64;

    loop {
        let bytes_read = reader.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }

        crc32.update(&buffer[..bytes_read]);
        md5.update(&buffer[..bytes_read]);
        sha1.update(&buffer[..bytes_read]);
        total_size += bytes_read as u64;
    }

    let crc32_result = crc32.finalize();
    let md5_result = hex::encode(md5.finalize());
    let sha1_result = hex::encode(sha1.finalize());

    Ok((crc32_result, md5_result, sha1_result, total_size))
}

/// Get the full path to a ROM
pub fn get_rom_path(roms_path: &Path, relative_path: &Path) -> PathBuf {
    roms_path.join(relative_path)
}

/// Read the actual ROM data from disk (handles ZIP archives)
pub fn read_rom_data(
    roms_path: &Path,
    metadata: &crate::models::RomMetadata,
) -> io::Result<Vec<u8>> {
    let full_path = get_rom_path(roms_path, &metadata.path);
    if metadata.is_archive {
        let file = File::open(&full_path)?;
        let mut archive = ZipArchive::new(BufReader::new(file))?;

        // Use the relative path inside the archive
        let archive_name = metadata
            .archive_path
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid archive path"))?;

        let mut rom_file = archive.by_name(archive_name).map_err(|e| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("ROM not found in archive: {}", e),
            )
        })?;

        let mut buffer = Vec::with_capacity(rom_file.size() as usize);
        rom_file.read_to_end(&mut buffer)?;
        Ok(buffer)
    } else {
        fs::read(&full_path)
    }
}
