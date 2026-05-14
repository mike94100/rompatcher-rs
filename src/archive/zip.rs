use std::io::{Cursor, Read, Write};

/// Open a ZIP archive from raw bytes.
fn open(data: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>, String> {
    zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("Invalid zip archive: {e}"))
}

/// Extract a single file by path from a ZIP archive.
pub fn extract_by_path(data: &[u8], path: &str) -> Result<Vec<u8>, String> {
    let mut archive = open(data)?;
    let mut file = archive
        .by_path(path)
        .map_err(|_| format!("File '{path}' not found in archive"))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)
        .map_err(|e| format!("Failed to extract file: {e}"))?;
    Ok(buf)
}

/// List all files in a ZIP archive whose names match a predicate.
pub fn list<P>(data: &[u8], predicate: P) -> Result<Vec<String>, String>
where
    P: Fn(&str) -> bool,
{
    let mut archive = open(data)?;
    let mut files: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            let file = archive.by_index(i).ok()?;
            if !file.is_file() {
                return None;
            }
            let name = file.name().to_string();
            if predicate(&name) { Some(name) } else { None }
        })
        .collect();
    files.sort();
    Ok(files)
}

/// List patch files inside a ZIP archive.
pub fn list_patches(data: &[u8]) -> Result<Vec<String>, String> {
    list(data, |name| {
        let lower = name.to_lowercase();
        lower.ends_with(".ips")
            || lower.ends_with(".ups")
            || lower.ends_with(".bps")
            || lower.ends_with(".xdelta")
            || lower.ends_with(".vcdiff")
    })
}

/// List ROM files inside a ZIP archive.
pub fn list_roms(data: &[u8]) -> Result<Vec<String>, String> {
    list(data, |name| {
        let lower = name.to_lowercase();
        lower.ends_with(".gba")
            || lower.ends_with(".nes")
            || lower.ends_with(".smc")
            || lower.ends_with(".sfc")
            || lower.ends_with(".z64")
            || lower.ends_with(".gb")
            || lower.ends_with(".gbc")
            || lower.ends_with(".gba")
            || lower.ends_with(".nds")
            || lower.ends_with(".bin")
            || lower.ends_with(".iso")
    })
}

/// Create a ZIP archive containing a single file.
pub fn create(filename: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(filename, options)
            .map_err(|e| format!("Failed to create ZIP entry: {e}"))?;
        zip.write_all(data)
            .map_err(|e| format!("Failed to write ZIP data: {e}"))?;
        zip.finish()
            .map_err(|e| format!("Failed to finalize ZIP: {e}"))?;
    }
    Ok(buf)
}
