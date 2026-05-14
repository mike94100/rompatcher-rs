use super::{PatchError, read_vlu};

/// Check if data has BPS magic header ("BPS1")
pub fn checkmagic(data: &[u8]) -> bool {
    data.len() >= 4 && &data[0..4] == b"BPS1"
}

/// Apply BPS patch
pub fn patch(patch_data: &[u8], rom_data: &[u8]) -> Result<Vec<u8>, PatchError> {
    // Verify header
    if !checkmagic(patch_data) {
        return Err(PatchError::Invalid {
            e: format!("Invalid BPS magic"),
        });
    }

    let mut pos = 4;

    // Read VLV sizes
    let (source_size, bytes_read) = read_vlu(&patch_data[pos..]);
    pos += bytes_read;

    let (target_size, bytes_read) = read_vlu(&patch_data[pos..]);
    pos += bytes_read;

    // Skip metadata
    let (metadata_size, bytes_read) = read_vlu(&patch_data[pos..]);
    pos += bytes_read;
    pos += metadata_size;

    if source_size != rom_data.len() {
        return Err(PatchError::Invalid {
            e: format!(
                "Source size mismatch: expected {}, got {}",
                source_size,
                rom_data.len()
            ),
        });
    };

    let mut output = vec![0u8; target_size];
    let mut output_pos = 0usize;
    let mut source_offset = 0isize;
    let mut target_offset = 0isize;

    let actions_end = patch_data.len() - 12;

    while pos < actions_end {
        let (action, bytes_read) = read_vlu(&patch_data[pos..]);
        pos += bytes_read;

        let action_type = action & 3;
        let length = (action >> 2) + 1;

        match action_type {
            0 => {
                // SourceRead
                for _ in 0..length {
                    if output_pos < output.len() && output_pos < rom_data.len() {
                        output[output_pos] = rom_data[output_pos];
                    }
                    output_pos += 1;
                }
            }
            1 => {
                // TargetRead
                for _ in 0..length {
                    if output_pos < output.len() && pos < actions_end {
                        output[output_pos] = patch_data[pos];
                        pos += 1;
                    }
                    output_pos += 1;
                }
            }
            2 => {
                // SourceCopy
                let (data, bytes_read) = read_vlu(&patch_data[pos..]);
                pos += bytes_read;
                source_offset += if data & 1 != 0 {
                    -((data >> 1) as isize)
                } else {
                    (data >> 1) as isize
                };
                for _ in 0..length {
                    if output_pos < output.len() && (source_offset as usize) < rom_data.len() {
                        output[output_pos] = rom_data[source_offset as usize];
                    }
                    output_pos += 1;
                    source_offset += 1;
                }
            }
            3 => {
                // TargetCopy
                let (data, bytes_read) = read_vlu(&patch_data[pos..]);
                pos += bytes_read;
                target_offset += if data & 1 != 0 {
                    -((data >> 1) as isize)
                } else {
                    (data >> 1) as isize
                };
                for _ in 0..length {
                    if output_pos < output.len() && (target_offset as usize) < output_pos {
                        output[output_pos] = output[target_offset as usize];
                    }
                    output_pos += 1;
                    target_offset += 1;
                }
            }
            _ => {
                return Err(PatchError::Invalid {
                    e: format!("Unknown BPS action type: {action_type}"),
                });
            }
        }
    }

    // Verify target CRC32 (stored at -8..-4 in the 12-byte footer)
    let stored_target_crc = u32::from_le_bytes(
        patch_data[patch_data.len() - 8..patch_data.len() - 4]
            .try_into()
            .unwrap(),
    );
    let computed_target_crc = crc32fast::hash(&output);
    if stored_target_crc != computed_target_crc {
        return Err(PatchError::Invalid {
            e: format!("CRC32 verification failed"),
        });
    }
    Ok(output)
}
