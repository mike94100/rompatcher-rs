# rompatcher-rs

`rompatcher-rs` is a versatile patching utility written in Rust. It provides a CLI and HTTP API, allowing users to apply various patch formats (IPS, UPS, BPS) to their save ROMs.

## Features

- **ROM Scanning:** Recursively scans a specified directory for ROM files (with support for archives), extracts metadata, and stores it in a database
- **Patch Application:** Applies IPS, UPS, and BPS patch formats to ROM files
- **Configuration:** Configurable via command-line arguments or `config.toml` file
- **HTTP API:** Expose core functionalities via API for integration with other apps

## Supported Patch Formats

- **IPS (International Patching System)**
- **UPS (Universal Patching System)**
- **BPS (Byte Patch System)**

## Installation


```bash
# Clone the repository
git clone <https://github.com/your-repo/rompatcher-rs.git>
cd rompatcher-rs

# Build the project
cargo build --release

# The executable will be located at target/release/rompatcher-rs
# You can also install it globally:
cargo install --path .
```

## Usage

`rompatcher-rs` can be used via its CLI or by running it as an HTTP server.

### Command-Line Interface (CLI)

```bash
rompatcher-rs --help
```

#### Global Options

- `--roms-path <PATH>`: Path to the ROMs directory, defaults to `./roms`
- `--data-path <PATH>`: Path to the data directory, defaults to `./data`
- `--db-path <PATH>`: Path to the database directory, defaults to `./db`
- `--config <PATH>`: Path to a configuration toml file, defaults to `./config.toml`

#### Subcommands

##### `rompatcher-rs scan`
Scans the ROMs directory and updates the database

```bash
rompatcher-rs scan
```

##### `rompatcher-rs list`
Lists all ROMs currently in the database

```bash
rompatcher-rs list
```

##### `rompatcher-rs patch`
Applies a patch to a ROM.

- `-H, --hash <HASH>`: (Optional if supported by patch file) Hash of the target ROM
- `-p, --patch <FILE>`: Path to the patch file.
- `-z, --zip`: (Optional) Compress to .zip before saving
- `-o, --output <FILE>`: (Optional) Output filename, defaults to `<OriginalName>-patched.<ext>`

```bash
rompatcher-rs patch --hash 0x1234ABCD --patch my_patch.bps --output patched_rom
```

##### `rompatcher-rs serve`
Starts the HTTP server. This is the default subcommand if none is specified.

- `-P, --port <PORT>`: HTTP server port, defaults to `3000`

```bash
rompatcher-rs serve
# Or with custom port and paths
rompatcher-rs serve --port 3000 --roms-path /path/to/roms --data-path /var/lib/rompatcher
```

### HTTP API

When running in `serve` mode, `rompatcher-rs` exposes the following API endpoints:

#### `GET /health`
Checks the health of the server.

**Response:**
```json
{
  "status": "ok",
  "version": "0.1.0"
}
```

#### `POST /api/scan`
Triggers a scan of the ROMs directory and updates the database.

**Request:** None

**Response:**
```json
{
  "total": 100,
  "added": 5,
  "updated": 2,
  "removed": 3
}
```

#### `POST /api/patch`
Applies a patch to a specified ROM.

**Request:** `multipart/form-data`
- `patch`: The patch file itself
- `target_hash`: (Optional if supported py patch file) The hash of the target ROM
- `hash_type`: (Optional) The type of hash (CRC32, MD5, SHA1)
- `output_name` (Optional): Desired filename for the patched ROM
- `zip` (Optional): Boolean (`true`/`false`) to indicate if the patched ROM should be compressed into a ZIP archive.
- `save_on_server` (Optional): Boolean (`true`/`false`) to indicate if the patched ROM should be saved on the server

**Response (Success):**
```json
{
  "name": "my_rom_patched.bin",
  "size": 1048576,
  "saved": true,
  "path": "/path/to/my_rom_patched.bin"
}
```

**Response (Error):**
```json
{
  "error": "ROM hash not found",
  "hash": "0xABCD1234"
}
```

## Configuration

`rompatcher-rs` can be configured in the following order:
1. Path specified by the `--config` CLI flag
2. `$XDG_CONFIG_HOME/rompatcher/config.toml`
3. `./data/config.toml`

If no configuration is provided, the following defaults are used:
- `roms_path`: `./roms`
- `data_path`: `./data`
- `port`: `3000`
