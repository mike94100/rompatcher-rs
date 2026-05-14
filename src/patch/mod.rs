use std::fmt;
use std::io;
use std::path::Path;
use thiserror::Error;

pub mod bps;
pub mod ips;
pub mod ups;
pub mod vcdiff;

#[derive(Error, Debug)]
pub enum PatchError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("Patch format is unknown")]
    Unknown,
    #[error("Invalid patch: {e}")]
    Invalid { e: String },
    #[error("Feature not supported: {e}")]
    Unsupported { e: String },
    #[error("Source checksum not provided by patch: {e}")]
    SourceRomRequired { e: String },
}

/// Supported patch formats
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchFormat {
    Ips,
    Ups,
    Bps,
    Vcdiff,
}

impl fmt::Display for PatchFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatchFormat::Ips => write!(f, "ips"),
            PatchFormat::Ups => write!(f, "ups"),
            PatchFormat::Bps => write!(f, "bps"),
            PatchFormat::Vcdiff => write!(f, "vcdiff"),
        }
    }
}

/// Detect patch format from magic number
pub fn detect_format(data: &[u8]) -> Result<PatchFormat, PatchError> {
    match () {
        () if ips::checkmagic(data) => return Ok(PatchFormat::Ips),
        () if ups::checkmagic(data) => return Ok(PatchFormat::Ups),
        () if bps::checkmagic(data) => return Ok(PatchFormat::Bps),
        () if vcdiff::checkmagic(data) => return Ok(PatchFormat::Vcdiff),
        () => Err(PatchError::Unknown),
    }
}

/// Extract source CRC32 from patch data.
/// This is the checksum of the base ROM.
/// Supported by UPS & BPS.
pub fn get_source_crc32(data: &[u8]) -> Result<u32, PatchError> {
    let format = detect_format(data)?;
    match format {
        PatchFormat::Ups | PatchFormat::Bps => {
            if data.len() < 12 {
                return Err(PatchError::Invalid {
                    e: format!("patch data too short"),
                });
            }
            let footer_start = data.len() - 12;
            Ok(u32::from_le_bytes([
                data[footer_start],
                data[footer_start + 1],
                data[footer_start + 2],
                data[footer_start + 3],
            ]))
        }
        _ => Err(PatchError::Unsupported {
            e: format!("{format} does not support source CRC32"),
        }),
    }
}

/// Extract target CRC32 from patch data.
/// This is the checksum of the patched ROM.
/// Supported by UPS & BPS.
pub fn get_target_crc32(data: &[u8]) -> Result<u32, PatchError> {
    let format = detect_format(data)?;
    match format {
        PatchFormat::Ups | PatchFormat::Bps => {
            if data.len() < 12 {
                return Err(PatchError::Invalid {
                    e: format!("patch data too short"),
                });
            }
            let footer_start = data.len() - 8;
            Ok(u32::from_le_bytes([
                data[footer_start],
                data[footer_start + 1],
                data[footer_start + 2],
                data[footer_start + 3],
            ]))
        }
        _ => Err(PatchError::Unsupported {
            e: format!("{format} does not support target CRC32"),
        }),
    }
}

/// Extract patch CRC32 from patch data.
/// This is the checksum of the patch file of data prior to this value.
/// Supported by UPS & BPS.
pub fn get_patch_crc32(data: &[u8]) -> Result<u32, PatchError> {
    let format = detect_format(data)?;
    match format {
        PatchFormat::Ups | PatchFormat::Bps => {
            if data.len() < 12 {
                return Err(PatchError::Invalid {
                    e: format!("patch data too short"),
                });
            }
            let footer_start = data.len() - 4;
            Ok(u32::from_le_bytes([
                data[footer_start],
                data[footer_start + 1],
                data[footer_start + 2],
                data[footer_start + 3],
            ]))
        }
        _ => Err(PatchError::Unsupported {
            e: format!("{format} does not support patch CRC32"),
        }),
    }
}

/// Apply a patch using file paths. Format checked via magic number.
pub fn apply_patch(patch_path: &Path, rom_path: &Path) -> Result<Vec<u8>, PatchError> {
    let patch_data = std::fs::read(patch_path).map_err(PatchError::Io)?;
    let rom_data = std::fs::read(rom_path).map_err(PatchError::Io)?;
    apply_patch_bytes(&patch_data, &rom_data)
}

/// Apply a patch to using raw data
/// Allowed formats: IPS, UPS, BPS, VCDIFF, XDELTA
pub fn apply_patch_bytes(patch_data: &[u8], rom_data: &[u8]) -> Result<Vec<u8>, PatchError> {
    let format = detect_format(patch_data)?;
    match format {
        PatchFormat::Ips => ips::patch(patch_data, rom_data),
        PatchFormat::Ups => ups::patch(patch_data, rom_data),
        PatchFormat::Bps => bps::patch(patch_data, rom_data),
        PatchFormat::Vcdiff => vcdiff::patch(patch_data, rom_data),
    }
}

/// Read Variable Length Value (VLV)
/// Used by UPS and BPS.
pub fn read_vlu(data: &[u8]) -> (usize, usize) {
    let mut value = 0usize;
    let mut shift = 1usize;
    let mut bytes_read = 0usize;

    for (i, &byte) in data.iter().enumerate() {
        bytes_read = i + 1;
        value += (byte as usize & 0x7F) * shift;
        if (byte & 0x80) != 0 {
            break;
        }
        shift <<= 7;
        value += shift;
    }

    (value, bytes_read)
}
