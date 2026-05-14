use hex::ToHex;

use super::PatchError;

// Header indicator flags
const VCD_DECOMPRESS: u8 = 0x01;
const VCD_CODETABLE: u8 = 0x02;
const APP_HEADER: u8 = 0x04; // TBD

// Delta indicator flags
//const VCD_DATACOMP: u8 = 0x01;
//const VCD_INSTCOMP: u8 = 0x02;
//const VCD_ADDRCOMP: u8 = 0x04;

// Window indicator flags
const VCD_SOURCE: u8 = 0x01;
const VCD_TARGET: u8 = 0x02;
const VCD_ADLER32: u8 = 0x04;

// Instruction types
const VCD_NOOP: u8 = 0;
const VCD_ADD: u8 = 1;
const VCD_RUN: u8 = 2;
const VCD_COPY: u8 = 3;

/// Get VCDIFF magic header - [0xd6, 0xc3, 0xc4]
pub fn getmagic() -> [u8; 3] {
    [0xd6, 0xc3, 0xc4]
}

/// Check 3 bytes for VCDIFF magic header
pub fn checkmagic(data: &[u8]) -> bool {
    data[0..3] == getmagic()
}

/// Apply VDiff / XDelta patch
pub fn patch(patch_data: &[u8], rom_data: &[u8]) -> Result<Vec<u8>, PatchError> {
    if !checkmagic(patch_data) {
        return Err(PatchError::Invalid {
            e: format!("Invalid VCDIFF header"),
        });
    }

    let code_table = build_default_code_table();
    let mut parser = VCDIFFReader::new(patch_data, 0);

    // Parse header
    let _magic: String = parser.read_u32().to_be_bytes().iter().encode_hex_upper();
    let header_indicator = parser.read_u8();
    let vcd_decompress = header_indicator & VCD_DECOMPRESS;
    if vcd_decompress != 0 {
        return Err(PatchError::Unsupported {
            e: format!(
                "Unimplemented secondary decompressor flag: 0x{:02x}",
                vcd_decompress
            ),
        });
    }

    // Default as per RFC 3284
    let mut near_cache_size = 4;
    let mut same_cache_size = 3;

    if header_indicator & VCD_CODETABLE != 0 {
        let code_table_data_length = parser.read_7bit_encoded_int();
        if code_table_data_length > 0 {
            // Read custom near and same cache sizes
            near_cache_size = parser.read_u8() as usize;
            same_cache_size = parser.read_u8() as usize;

            // Skip the rest of the compressed code table data
            let remaining_code_table_data = code_table_data_length.saturating_sub(2);
            if remaining_code_table_data > 0 {
                parser.skip(remaining_code_table_data);
                return Err(PatchError::Unsupported {
                    e: format!("Custom code table data not supported"),
                });
            }
        }
    }
    if header_indicator & APP_HEADER != 0 {
        let app_data_len = parser.read_7bit_encoded_int();
        parser.skip(app_data_len);
    }

    // Position after the variable-length
    let header_end = parser.pos;

    // First pass: calculate total target file size
    let mut total_target_size = 0usize;
    while !parser.is_eof() {
        let win_header = decode_window_header(&mut parser)?;
        total_target_size =
            total_target_size.saturating_add(win_header.target_window_length as usize);
        parser.skip(
            (win_header.add_run_data_length as usize)
                .saturating_add(win_header.instructions_length as usize)
                .saturating_add(win_header.addresses_length as usize),
        );
    }

    // Allocate output buffer
    let mut output = vec![0u8; total_target_size];

    // Reset parser to header end
    parser.seek(header_end);

    let mut cache = VCDAddressCache::new(near_cache_size, same_cache_size);
    let mut target_window_pos = 0usize;

    // Re-parse window headers for actual decoding
    while !parser.is_eof() {
        let win_header = decode_window_header(&mut parser)?;

        let inst_stream_pos = parser
            .pos
            .saturating_add(win_header.add_run_data_length as usize);
        let addr_stream_pos =
            inst_stream_pos.saturating_add(win_header.instructions_length as usize);
        let inst_stream_end =
            inst_stream_pos.saturating_add(win_header.instructions_length as usize);

        let mut add_run_reader = VCDIFFReader::new(patch_data, parser.pos);
        let mut inst_reader = VCDIFFReader::new(patch_data, inst_stream_pos);
        let mut addr_reader = VCDIFFReader::new(patch_data, addr_stream_pos);

        cache.reset();
        let mut add_run_idx = 0usize;

        while inst_reader.pos < inst_stream_end {
            let instruction_index = inst_reader.read_u8() as usize;
            if inst_reader.pos > inst_reader.data.len() {
                break;
            }
            let instr_pair = &code_table[instruction_index];

            for &instr in instr_pair.iter() {
                let size_val = if instr.size == 0 && instr.type_ != VCD_NOOP {
                    inst_reader.read_7bit_encoded_int()
                } else {
                    instr.size as usize
                };

                if size_val == 0 && instr.type_ != VCD_NOOP {
                    continue;
                }

                match instr.type_ {
                    VCD_NOOP => continue,

                    VCD_ADD => {
                        let offset = target_window_pos + add_run_idx;
                        add_run_reader.copy_to_output(&mut output, offset, size_val);
                        add_run_idx = add_run_idx.saturating_add(size_val);
                    }

                    VCD_RUN => {
                        let run_byte = add_run_reader.read_u8();
                        let offset = target_window_pos + add_run_idx;
                        let end = offset.saturating_add(size_val);
                        if end <= output.len() {
                            output[offset..end].fill(run_byte);
                        }
                        add_run_idx = add_run_idx.saturating_add(size_val);
                    }

                    VCD_COPY => {
                        let addr = cache.decode_address(
                            add_run_idx + win_header.src_segment_size as usize,
                            instr.mode,
                            &mut addr_reader,
                        );

                        let out_off = target_window_pos.wrapping_add(add_run_idx);

                        if addr < win_header.src_segment_size as usize {
                            let abs_addr =
                                (win_header.src_segment_position as usize).wrapping_add(addr);
                            if win_header.indicator & VCD_SOURCE != 0 {
                                let src_end = abs_addr.saturating_add(size_val);
                                let dst_end = out_off.saturating_add(size_val);
                                if src_end <= rom_data.len() && dst_end <= output.len() {
                                    output[out_off..dst_end]
                                        .copy_from_slice(&rom_data[abs_addr..src_end]);
                                }
                            } else if win_header.indicator & VCD_TARGET != 0 {
                                for j in 0..size_val {
                                    let src = abs_addr.wrapping_add(j);
                                    let dst = out_off.wrapping_add(j);
                                    if dst < output.len() && src < output.len() {
                                        let val = output[src];
                                        output[dst] = val;
                                    }
                                }
                            }
                        } else {
                            let abs_addr = target_window_pos
                                .wrapping_sub(win_header.src_segment_size as usize)
                                .wrapping_add(addr);
                            for j in 0..size_val {
                                let src = abs_addr.wrapping_add(j);
                                let dst = out_off.wrapping_add(j);
                                if dst < output.len() && src < output.len() {
                                    let val = output[src];
                                    output[dst] = val;
                                }
                            }
                        }
                        add_run_idx = add_run_idx.saturating_add(size_val);
                    }

                    _ => {
                        return Err(PatchError::Invalid {
                            e: format!("Invalid VCDIFF instruction type"),
                        });
                    }
                }
            }
        }

        // Validate adler32 checksum if present
        if let Some(stored_adler) = win_header.adler32 {
            let computed_adler = adler32(
                &output,
                target_window_pos,
                win_header.target_window_length as usize,
            );
            if stored_adler != computed_adler {
                return Err(PatchError::Invalid {
                    e: format!("Adler32 verification failed"),
                });
            }
        }

        // Skip to next window
        parser.skip(
            (win_header.add_run_data_length as usize)
                .saturating_add(win_header.instructions_length as usize)
                .saturating_add(win_header.addresses_length as usize),
        );
        target_window_pos =
            target_window_pos.wrapping_add(win_header.target_window_length as usize);
    }

    Ok(output)
}

/// Compute Adler-32 checksum over a slice of data
fn adler32(data: &[u8], offset: usize, len: usize) -> u32 {
    const MOD: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    let end = (offset + len).min(data.len());
    for &byte in &data[offset..end] {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[derive(Clone, Copy)]
struct VCDInstruction {
    type_: u8,
    size: u8,
    mode: u8,
}

/// Build the default code table per RFC 3284
fn build_default_code_table() -> [[VCDInstruction; 2]; 256] {
    let mut table = [[VCDInstruction {
        type_: VCD_NOOP,
        size: 0,
        mode: 0,
    }; 2]; 256];
    let mut idx = 0;

    // 0: RUN, NOOP
    table[idx] = [
        VCDInstruction {
            type_: VCD_RUN,
            size: 0,
            mode: 0,
        },
        VCDInstruction {
            type_: VCD_NOOP,
            size: 0,
            mode: 0,
        },
    ];
    idx += 1;

    // 1-18: ADD sizes 0-17, NOOP
    for size in 0..18 {
        table[idx] = [
            VCDInstruction {
                type_: VCD_ADD,
                size,
                mode: 0,
            },
            VCDInstruction {
                type_: VCD_NOOP,
                size: 0,
                mode: 0,
            },
        ];
        idx += 1;
    }

    // 19-162: COPY for modes 0-8
    for mode in 0..9 {
        // COPY size=0
        table[idx] = [
            VCDInstruction {
                type_: VCD_COPY,
                size: 0,
                mode,
            },
            VCDInstruction {
                type_: VCD_NOOP,
                size: 0,
                mode: 0,
            },
        ];
        idx += 1;
        // COPY sizes 4-18
        for size in 4..19 {
            table[idx] = [
                VCDInstruction {
                    type_: VCD_COPY,
                    size,
                    mode,
                },
                VCDInstruction {
                    type_: VCD_NOOP,
                    size: 0,
                    mode: 0,
                },
            ];
            idx += 1;
        }
    }

    // 163-234: ADD + COPY for modes 0-5
    for mode in 0..6 {
        for add_size in 1..5 {
            for copy_size in 4..7 {
                table[idx] = [
                    VCDInstruction {
                        type_: VCD_ADD,
                        size: add_size,
                        mode: 0,
                    },
                    VCDInstruction {
                        type_: VCD_COPY,
                        size: copy_size,
                        mode,
                    },
                ];
                idx += 1;
            }
        }
    }

    // 235-246: ADD + COPY for modes 6-8
    for mode in 6..9 {
        for add_size in 1..5 {
            table[idx] = [
                VCDInstruction {
                    type_: VCD_ADD,
                    size: add_size,
                    mode: 0,
                },
                VCDInstruction {
                    type_: VCD_COPY,
                    size: 4,
                    mode,
                },
            ];
            idx += 1;
        }
    }

    // 247-255: COPY + ADD for modes 0-8
    for mode in 0..9 {
        table[idx] = [
            VCDInstruction {
                type_: VCD_COPY,
                size: 4,
                mode,
            },
            VCDInstruction {
                type_: VCD_ADD,
                size: 1,
                mode: 0,
            },
        ];
        idx += 1;
    }

    table
}

struct VCDAddressCache {
    near: Vec<usize>,
    same: Vec<usize>,
    next_slot: usize,
    near_size: usize,
    same_size: usize,
}

impl VCDAddressCache {
    fn new(near_size: usize, same_size: usize) -> Self {
        Self {
            near: vec![0; near_size],
            same: vec![0; same_size * 256],
            next_slot: 0,
            near_size,
            same_size,
        }
    }

    fn reset(&mut self) {
        self.next_slot = 0;
        self.near.fill(0);
        self.same.fill(0);
    }

    fn decode_address(&mut self, here: usize, mode: u8, reader: &mut VCDIFFReader) -> usize {
        let address = if mode == 0 {
            reader.read_7bit_encoded_int()
        } else if mode == 1 {
            here.wrapping_sub(reader.read_7bit_encoded_int())
        } else if (mode as usize) < 2 + self.near_size {
            let idx = (mode as usize) - 2;
            self.near[idx].wrapping_add(reader.read_7bit_encoded_int())
        } else {
            let m = (mode as usize) - (2 + self.near_size);
            let byte = reader.read_u8();
            self.same[m * 256 + byte as usize]
        };

        self.update(address);
        address
    }

    fn update(&mut self, address: usize) {
        if self.near_size > 0 {
            self.near[self.next_slot] = address;
            self.next_slot = (self.next_slot + 1) % self.near_size;
        }
        if self.same_size > 0 {
            let total = self.same_size * 256;
            self.same[address % total] = address;
        }
    }
}

struct VCDIFFReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> VCDIFFReader<'a> {
    /// Create new reader at a set position
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos }
    }
    /// Read a single byte
    fn read_u8(&mut self) -> u8 {
        if self.pos >= self.data.len() {
            return 0;
        }
        let byte = self.data[self.pos];
        self.pos += 1;
        byte
    }
    /// Read four bytes
    fn read_u32(&mut self) -> u32 {
        if self.pos + 4 > self.data.len() {
            self.pos = self.data.len();
            return 0;
        }
        let val = u32::from_be_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        val
    }
    /// Read a 7-bit encoded integer
    fn read_7bit_encoded_int(&mut self) -> usize {
        let mut num = 0usize;
        loop {
            let bits = self.read_u8();
            num = num.wrapping_shl(7) | (bits & 0x7f) as usize;
            if bits & 0x80 == 0 {
                break;
            }
        }
        num
    }
    /// Skip a number of bytes
    fn skip(&mut self, len: usize) {
        self.pos += len;
    }
    /// Seek to a specific byte (first byte = 0)
    fn seek(&mut self, byte: usize) {
        self.pos = byte;
    }
    /// Copy bytes to output buffer
    fn copy_to_output(&mut self, output: &mut [u8], offset: usize, len: usize) {
        let end = offset + len;
        if end > output.len() || self.pos + len > self.data.len() {
            return;
        }
        output[offset..end].copy_from_slice(&self.data[self.pos..self.pos + len]);
        self.pos += len;
    }
    /// Check if reader is at end of data
    fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }
}

struct WindowHeader {
    indicator: u8,
    src_segment_size: u32,
    src_segment_position: u32,
    target_window_length: u32,
    add_run_data_length: u32,
    instructions_length: u32,
    addresses_length: u32,
    adler32: Option<u32>,
}

fn decode_window_header(reader: &mut VCDIFFReader) -> Result<WindowHeader, PatchError> {
    let indicator = reader.read_u8();
    let (mut src_segment_size, mut src_segment_position) = (0, 0);
    if indicator & (VCD_SOURCE | VCD_TARGET) != 0 {
        (src_segment_size, src_segment_position) = (
            reader.read_7bit_encoded_int() as u32,
            reader.read_7bit_encoded_int() as u32,
        )
    };

    let _delta_length = reader.read_7bit_encoded_int();
    let target_window_length = reader.read_7bit_encoded_int() as u32;

    let delta_indicator = reader.read_u8();
    if delta_indicator != 0 {
        return Err(PatchError::Unsupported {
            e: format!("Unimplemented secondary compression: {delta_indicator:02x}"),
        });
    }

    let add_run_data_length = reader.read_7bit_encoded_int() as u32;
    let instructions_length = reader.read_7bit_encoded_int() as u32;
    let addresses_length = reader.read_7bit_encoded_int() as u32;

    let adler32 = if indicator & VCD_ADLER32 != 0 {
        Some(reader.read_u32())
    } else {
        None
    };

    Ok(WindowHeader {
        indicator,
        src_segment_size,
        src_segment_position,
        target_window_length,
        add_run_data_length,
        instructions_length,
        addresses_length,
        adler32,
    })
}
