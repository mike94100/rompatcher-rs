use super::{PatchError, read_vlu};

/// Check if data has UPS magic header ("UPS1")
pub fn checkmagic(data: &[u8]) -> bool {
    data.len() >= 4 && &data[0..4] == b"UPS1"
}

/// Apply UPS patch
pub fn patch(patch_data: &[u8], rom_data: &[u8]) -> Result<Vec<u8>, PatchError> {
    // Verify header
    if !checkmagic(patch_data) {
        return Err(PatchError::Invalid {
            e: format!("Invalid UPS magic"),
        });
    }

    let mut pos = 4;

    // Read VLV sizes
    let (source_size, bytes_read) = read_vlu(&patch_data[pos..]);
    pos += bytes_read;

    let (target_size, bytes_read) = read_vlu(&patch_data[pos..]);
    pos += bytes_read;

    // Verify source size matches input
    if source_size != rom_data.len() {
        return Err(PatchError::Invalid {
            e: format!(
                "Source size mismatch: expected {}, got {}",
                source_size,
                rom_data.len()
            ),
        });
    }

    let mut output = rom_data.to_vec();
    output.resize(target_size, 0);

    let footer_start = patch_data.len() - 12;
    let mut current_offset = 0usize;

    while pos < footer_start {
        let (relative_offset, bytes_read) = read_vlu(&patch_data[pos..]);
        pos += bytes_read;
        current_offset += relative_offset;

        while pos < footer_start {
            let b = patch_data[pos];
            pos += 1;
            if b == 0 {
                break;
            }
            if current_offset < output.len() {
                output[current_offset] ^= b;
            }
            current_offset += 1;
        }
        current_offset += 1;
    }

    // Verify target CRC32 (stored at -8..-4 in the 12-byte footer)
    let stored_crc = u32::from_le_bytes(
        patch_data[patch_data.len() - 8..patch_data.len() - 4]
            .try_into()
            .unwrap(),
    );
    let computed_crc = crc32fast::hash(&output);
    if stored_crc != computed_crc {
        return Err(PatchError::Invalid {
            e: format!("CRC32 verification failed"),
        });
    }
    Ok(output)
}
