use super::PatchError;

/// Check if data has IPS magic header
pub fn checkmagic(data: &[u8]) -> bool {
    data.len() >= 5 && &data[0..5] == b"PATCH"
}

/// Apply IPS patch
pub fn patch(patch_data: &[u8], rom_data: &[u8]) -> Result<Vec<u8>, PatchError> {
    let parsed = parse(patch_data)?;
    let mut output = build_output(rom_data, &parsed);
    apply_records(&parsed.records, &mut output);
    Ok(output)
}

/// Parsed IPS patch data
struct ParsedPatch {
    pub records: Vec<Record>,
    pub truncate_to: Option<usize>,
    pub has_ebp: bool,
}

struct Record {
    offset: usize,
    is_rle: bool,
    data: Vec<u8>,     // data bytes (empty for RLE)
    run_length: usize, // only valid when is_rle
    byte: u8,          // RLE byte (only valid when is_rle)
}

/// Parse IPS patch data into records, truncate size, and EBP flag
fn parse(patch_data: &[u8]) -> Result<ParsedPatch, PatchError> {
    let patch_len = patch_data.len();
    let mut pos = 5; // Skip "PATCH"

    let mut records: Vec<Record> = Vec::new();
    let mut truncate_to: Option<usize> = None;
    let mut has_ebp = false;

    while pos + 3 <= patch_len {
        let offset = ((patch_data[pos] as usize) << 16)
            | ((patch_data[pos + 1] as usize) << 8)
            | (patch_data[pos + 2] as usize);
        pos += 3;

        if offset == 0x454F46 {
            if pos >= patch_len {
                break;
            } else if pos + 3 == patch_len {
                truncate_to = Some(
                    ((patch_data[pos] as usize) << 16)
                        | ((patch_data[pos + 1] as usize) << 8)
                        | (patch_data[pos + 2] as usize),
                );
                break;
            } else if patch_data[pos] == b'{' {
                has_ebp = true;
                break;
            }
            break;
        }

        if pos + 2 > patch_len {
            return Err(PatchError::Invalid {
                e: format!("Incomplete IPS record"),
            });
        }

        let length = ((patch_data[pos] as usize) << 8) | (patch_data[pos + 1] as usize);
        pos += 2;

        if length == 0 {
            if pos + 3 > patch_len {
                return Err(PatchError::Invalid {
                    e: format!("Incomplete IPS RLE record"),
                });
            }
            let run_length = ((patch_data[pos] as usize) << 8) | (patch_data[pos + 1] as usize);
            pos += 2;
            let byte = patch_data[pos];
            pos += 1;

            records.push(Record {
                offset,
                is_rle: true,
                data: Vec::new(),
                run_length,
                byte,
            });
        } else {
            if pos + length > patch_len {
                return Err(PatchError::Invalid {
                    e: format!("Incomplete IPS data record"),
                });
            }

            let data = patch_data[pos..pos + length].to_vec();
            pos += length;

            records.push(Record {
                offset,
                is_rle: false,
                data,
                run_length: 0,
                byte: 0,
            });
        }
    }

    Ok(ParsedPatch {
        records,
        truncate_to,
        has_ebp,
    })
}

/// Build output buffer based on parsed patch data and input data
fn build_output(rom_data: &[u8], parsed: &ParsedPatch) -> Vec<u8> {
    let output = if let Some(trunc_size) = parsed.truncate_to {
        if trunc_size > rom_data.len() {
            let mut buf = Vec::with_capacity(trunc_size);
            buf.extend_from_slice(rom_data);
            buf.resize(trunc_size, 0);
            buf
        } else {
            rom_data[..trunc_size].to_vec()
        }
    } else if parsed.has_ebp {
        let mut new_size = rom_data.len();
        for rec in &parsed.records {
            let end = if rec.is_rle {
                rec.offset + rec.run_length
            } else {
                rec.offset + rec.data.len()
            };
            if end > new_size {
                new_size = end;
            }
        }
        if new_size == rom_data.len() {
            rom_data.to_vec()
        } else {
            let mut buf = Vec::with_capacity(new_size);
            buf.extend_from_slice(rom_data);
            buf.resize(new_size, 0);
            buf
        }
    } else {
        let mut new_size = rom_data.len();
        for rec in &parsed.records {
            let end = if rec.is_rle {
                rec.offset + rec.run_length
            } else {
                rec.offset + rec.data.len()
            };
            if end > new_size {
                new_size = end;
            }
        }
        if new_size == rom_data.len() {
            rom_data.to_vec()
        } else {
            let mut buf = Vec::with_capacity(new_size);
            buf.extend_from_slice(rom_data);
            buf.resize(new_size, 0);
            buf
        }
    };
    output
}

/// Apply records to output buffer
fn apply_records(records: &[Record], output: &mut Vec<u8>) {
    for rec in records {
        if rec.is_rle {
            let end = rec.offset + rec.run_length;
            if end > output.len() {
                output.resize(end, 0);
            }
            output[rec.offset..end].fill(rec.byte);
        } else {
            let end = rec.offset + rec.data.len();
            if end > output.len() {
                output.resize(end, 0);
            }
            output[rec.offset..end].copy_from_slice(&rec.data);
        }
    }
}

#[test]
fn test_ips_truncation_before_records() {
    let input: Vec<u8> = (0..20u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 15;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    let data_len: u16 = 5;
    p.push((data_len >> 8) as u8);
    p.push(data_len as u8);
    p.extend_from_slice(&[10, 11, 12, 13, 14]);

    p.extend_from_slice(b"EOF");
    let trunc_size: u32 = 10;
    p.push((trunc_size >> 16) as u8);
    p.push((trunc_size >> 8) as u8);
    p.push(trunc_size as u8);

    let result = patch(&p, &input).expect("IPS patch should succeed");

    let mut expected = input[..10].to_vec();
    expected.resize(20, 0);
    expected[15..20].copy_from_slice(&[10, 11, 12, 13, 14]);

    assert_eq!(result, expected, "Truncation before records failed");
}

#[test]
fn test_ips_expansion_no_truncation() {
    let input: Vec<u8> = (0..10u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 15;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    let data_len: u16 = 5;
    p.push((data_len >> 8) as u8);
    p.push(data_len as u8);
    p.extend_from_slice(&[100, 101, 102, 103, 104]);

    p.extend_from_slice(b"EOF");

    let result = patch(&p, &input).expect("IPS patch should succeed");

    let mut expected = input.clone();
    expected.resize(20, 0);
    expected[15..20].copy_from_slice(&[100, 101, 102, 103, 104]);

    assert_eq!(result, expected, "Expansion without truncation failed");
}

#[test]
fn test_ips_rle_record() {
    let input: Vec<u8> = (0..10u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 5;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    p.push(0x00);
    p.push(0x00);
    let run_len: u16 = 5;
    p.push((run_len >> 8) as u8);
    p.push(run_len as u8);
    p.push(0xFF);

    p.extend_from_slice(b"EOF");

    let result = patch(&p, &input).expect("IPS RLE patch should succeed");

    let mut expected = input.clone();
    expected[5..10].fill(0xFF);

    assert_eq!(result, expected, "RLE record failed");
}

#[test]
fn test_ips_ebp_metadata() {
    let input: Vec<u8> = (0..10u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 3;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    let data_len: u16 = 2;
    p.push((data_len >> 8) as u8);
    p.push(data_len as u8);
    p.extend_from_slice(&[0xAA, 0xBB]);

    p.extend_from_slice(b"EOF");
    p.extend_from_slice(b"{\"patcher\":\"EBPatcher\",\"Author\":\"Test\"}");

    let result = patch(&p, &input).expect("IPS EBP patch should succeed");

    let mut expected = input.clone();
    expected[3..5].copy_from_slice(&[0xAA, 0xBB]);

    assert_eq!(result, expected, "EBP metadata handling failed");
    assert_eq!(result.len(), 10, "EBP should not truncate");
}

#[test]
fn test_ips_simple_record() {
    let input: Vec<u8> = (0..10u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 2;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    let data_len: u16 = 3;
    p.push((data_len >> 8) as u8);
    p.push(data_len as u8);
    p.extend_from_slice(&[0x10, 0x20, 0x30]);

    p.extend_from_slice(b"EOF");

    let result = patch(&p, &input).expect("IPS simple patch should succeed");

    let mut expected = input.clone();
    expected[2..5].copy_from_slice(&[0x10, 0x20, 0x30]);

    assert_eq!(result, expected, "Simple record failed");
}

#[test]
fn test_ips_multiple_records() {
    let input: Vec<u8> = (0..20u8).collect();

    let mut p: Vec<u8> = Vec::new();
    p.extend_from_slice(b"PATCH");

    let offset: u32 = 0;
    p.push((offset >> 16) as u8);
    p.push((offset >> 8) as u8);
    p.push(offset as u8);
    let data_len: u16 = 2;
    p.push((data_len >> 8) as u8);
    p.push(data_len as u8);
    p.extend_from_slice(&[0xFF, 0xFE]);

    let offset2: u32 = 18;
    p.push((offset2 >> 16) as u8);
    p.push((offset2 >> 8) as u8);
    p.push(offset2 as u8);
    p.push(0x00);
    p.push(0x00);
    let run_len: u16 = 2;
    p.push((run_len >> 8) as u8);
    p.push(run_len as u8);
    p.push(0xAA);

    p.extend_from_slice(b"EOF");

    let result = patch(&p, &input).expect("IPS multiple records should succeed");

    let mut expected = input.clone();
    expected[0..2].copy_from_slice(&[0xFF, 0xFE]);
    expected[18..20].fill(0xAA);

    assert_eq!(result, expected, "Multiple records failed");
}

#[test]
fn test_ips_invalid_header() {
    let p = b"NOTPATCH";
    let input = vec![0u8; 10];
    let result = patch(p, &input);
    assert!(result.is_err(), "Invalid header should error");
}
