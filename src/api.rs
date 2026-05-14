use crate::AppState;
use crate::archive;
use crate::db::{self, DbError};
use crate::models::{RomMetadata, ScanResult};
use crate::patch;
use crate::scanner;
use axum::{
    Json,
    extract::{Multipart, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

type ApiResult<T> = Result<T, (StatusCode, Json<serde_json::Value>)>;

/// Read a multipart field as raw bytes.
async fn read_field_bytes(field: axum::extract::multipart::Field<'_>) -> ApiResult<Vec<u8>> {
    field.bytes().await.map(|b| b.to_vec()).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": format!("Failed to read field: {}", e)})),
        )
    })
}

/// Read a multipart field as a String.
async fn read_field_string(field: axum::extract::multipart::Field<'_>) -> ApiResult<String> {
    read_field_bytes(field)
        .await
        .map(|b| String::from_utf8_lossy(&b).to_string())
}

// ── ROM JSON helpers ────────────────────────────────────────────────

fn rom_to_json(hash: &str, meta: &RomMetadata) -> serde_json::Value {
    json!({
        "hash": hash,
        "path": meta.path,
        "archive_path": meta.archive_path,
        "is_archive": meta.is_archive,
        "crc32": format!("{:08x}", meta.crc32),
        "md5": meta.md5,
        "sha1": meta.sha1,
        "size": meta.size,
    })
}

// ── Error helper ────────────────────────────────────────────────────

fn api_error(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (status, Json(json!({"error": msg.into()})))
}

/// Health check endpoint
pub async fn health() -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

/// Return UI configuration defaults (toggle states)
pub async fn ui_config(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "saveonserver": state.cfg.saveonserver,
        "downloadlocal": state.cfg.downloadlocal,
        "compress": state.cfg.compress,
        "patch_rules": state.cfg.patches,
    }))
}

/// List all ROMs in the database
pub async fn list_roms(State(state): State<AppState>) -> ApiResult<Json<Vec<serde_json::Value>>> {
    match db::get_all_roms(&state.db) {
        Ok(roms) => {
            let list: Vec<_> = roms.into_iter().map(|m| rom_to_json("", &m)).collect();
            Ok(Json(list))
        }
        Err(e) => Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"))),
    }
}

/// Scan the ROMs directory and update the database
pub async fn scan(State(state): State<AppState>) -> ApiResult<Json<ScanResult>> {
    match scanner::scan(&state.db, &state.roms_path) {
        Ok(result) => Ok(Json(result)),
        Err(e) => Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"))),
    }
}

/// Look up ROM metadata from a patch file (detects format and extracts source hash)
pub async fn lookup_rom(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    let mut patch_data: Option<Vec<u8>> = None;
    let mut patch_format: Option<String> = None;
    let mut patch_path: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("Multipart error: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        let file_name = field.file_name().map(|s| s.to_string());

        match name.as_str() {
            "patch" => {
                let bytes = read_field_bytes(field).await?;
                if let Some(ref fname) = file_name {
                    let ext = fname.rsplit('.').next().unwrap_or("").to_lowercase();
                    if ["ips", "ups", "bps", "xdelta", "vcdiff"].contains(&ext.as_str()) {
                        patch_format = Some(ext);
                    }
                }
                patch_data = Some(bytes);
            }
            "patch_path" => {
                patch_path = Some(read_field_string(field).await?);
            }
            _ => {}
        }
    }

    let mut patch_data =
        patch_data.ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "Missing patch file"))?;

    // Handle ZIP archive
    if patch_data.starts_with(b"PK\x03\x04") {
        if let Some(ref path) = patch_path {
            let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
            if ["ips", "ups", "bps", "xdelta", "vcdiff"].contains(&ext.as_str()) {
                patch_format = Some(ext);
            }
            patch_data = archive::extract_by_path(&patch_data, path)
                .map_err(|e| api_error(StatusCode::BAD_REQUEST, e))?;
        } else {
            let files = archive::list_patches(&patch_data)
                .map_err(|e| api_error(StatusCode::BAD_REQUEST, e))?;
            return Ok(Json(json!({"files": files})));
        }
    }

    let patch_format = patch_format
        .or_else(|| {
            patch::detect_format(&patch_data)
                .ok()
                .map(|f| f.to_string())
        })
        .ok_or_else(|| {
            api_error(
                StatusCode::BAD_REQUEST,
                "Could not detect patch format. Supported: IPS, UPS, BPS, XDELTA, VCDIFF",
            )
        })?;

    // Try to extract source hash
    let source_crc = patch::get_source_crc32(&patch_data).ok();

    // Try looking up by CRC32 first
    let rom_info = source_crc.and_then(|crc| {
        let hash = format!("{:08x}", crc);
        db::get_rom(&state.db, &hash).ok().map(|meta| (hash, meta))
    });

    Ok(Json(json!({
        "format": patch_format,
        "source_crc32": source_crc.map(|c| format!("{:08x}", c)),
        "rom": rom_info.map(|(hash, meta)| rom_to_json(&hash, &meta)),
    })))
}

/// Apply a patch to a ROM — returns the patched file as a download,
/// optionally saves it alongside the base ROM.
pub async fn patch(State(state): State<AppState>, mut multipart: Multipart) -> ApiResult<Response> {
    let mut patch_data: Option<Vec<u8>> = None;
    let mut target_hash: Option<String> = None;
    let mut output_name: Option<String> = None;
    let mut save_on_server = false;
    let mut patch_path: Option<String> = None;
    let mut compression: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| api_error(StatusCode::BAD_REQUEST, format!("Multipart error: {e}")))?
    {
        let name = field.name().unwrap_or("").to_string();

        match name.as_str() {
            "patch" => {
                patch_data = Some(read_field_bytes(field).await?);
            }
            "patch_path" => {
                patch_path = Some(read_field_string(field).await?);
            }
            "target_hash" => {
                target_hash = Some(read_field_string(field).await?);
            }
            "output_name" => {
                let val = read_field_string(field).await?;
                if !val.is_empty() {
                    let _ = output_name.insert(val);
                }
            }
            "compress" => {
                let val = read_field_string(field).await?;
                if val == "zip" {
                    compression = Some("zip".to_string());
                }
            }
            "save_on_server" => {
                let val = read_field_string(field).await?;
                save_on_server = val == "true" || val == "1";
            }
            _ => {}
        }
    }

    let mut patch_data =
        patch_data.ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "Missing patch file"))?;

    // Handle ZIP archive if needed
    if patch_data.starts_with(b"PK\x03\x04") {
        if let Some(ref path) = patch_path {
            patch_data = archive::extract_by_path(&patch_data, path)
                .map_err(|e| api_error(StatusCode::BAD_REQUEST, e))?;
        }
    }

    // Resolve hash
    let resolved_hash = match target_hash {
        Some(h) => h,
        None => match patch::get_source_crc32(&patch_data) {
            Ok(crc) => format!("{:08x}", crc),
            Err(_) => {
                return Err(api_error(
                    StatusCode::BAD_REQUEST,
                    "target_hash is required for this patch format. Only UPS and BPS support automatic identification.",
                ));
            }
        },
    };

    // Look up the ROM
    let metadata = match db::get_rom(&state.db, &resolved_hash) {
        Ok(m) => m,
        Err(DbError::NotFound(h)) => {
            return Err(api_error(
                StatusCode::NOT_FOUND,
                format!("ROM not found for hash: {h}"),
            ));
        }
        Err(e) => {
            return Err(api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {e}"),
            ));
        }
    };

    // Read the ROM file
    let input_data = match scanner::read_rom_data(&state.roms_path, &metadata) {
        Ok(data) => data,
        Err(e) => {
            return Err(api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to read ROM: {e}"),
            ));
        }
    };

    // Apply the patch
    let output_data = match patch::apply_patch_bytes(&patch_data, &input_data) {
        Ok(data) => data,
        Err(e) => {
            return Err(api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("Patch failed: {e}"),
            ));
        }
    };

    // Determine ROM extension
    let rom_path = if metadata.is_archive {
        &metadata.archive_path
    } else {
        &metadata.path
    };
    let ext = rom_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    // Use provided name or default to stem of the patch filename
    let output_filename = if let Some(ref name) = output_name {
        name.clone()
    } else {
        let stem = metadata
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "patched".to_string());
        format!("{stem}_patched")
    };

    // Prepare final payload (potentially zipped)
    let (final_data, download_ext) = match compression.as_deref() {
        Some("zip") => {
            let rom_filename = format!("{output_filename}{ext}");
            match archive::create(&rom_filename, &output_data) {
                Ok(zip_data) => (zip_data, ".zip".to_string()),
                Err(e) => {
                    tracing::error!("Failed to create ZIP: {e}");
                    (output_data, ext)
                }
            }
        }
        _ => (output_data, ext),
    };

    let download_filename = format!("{output_filename}{download_ext}");

    // Save alongside the base ROM if requested
    if save_on_server {
        let base_dir = state
            .roms_path
            .join(&metadata.path)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| state.roms_path.clone());

        std::fs::create_dir_all(&base_dir).ok();

        let save_path = base_dir.join(&download_filename);
        if let Err(e) = std::fs::write(&save_path, &final_data) {
            tracing::warn!("Failed to save patched ROM: {e}");
        } else {
            tracing::info!("Patched ROM saved to: {}", save_path.display());
        }
    }

    // Return the file as a download
    let content_type = if compression.as_deref() == Some("zip") {
        "application/zip"
    } else {
        "application/octet-stream"
    };

    let headers = [
        (header::CONTENT_TYPE, content_type),
        (
            header::CONTENT_DISPOSITION,
            &format!("attachment; filename=\"{download_filename}\""),
        ),
    ];

    Ok((headers, final_data).into_response())
}

/// Query parameters for deletion
#[derive(Debug, Deserialize)]
pub struct DeleteParams {
    pub hash: String,
}

/// Delete a ROM from the database
pub async fn delete_rom(
    State(state): State<AppState>,
    axum::extract::Query(params): axum::extract::Query<DeleteParams>,
) -> ApiResult<Json<serde_json::Value>> {
    match db::remove_rom(&state.db, &params.hash) {
        Ok(_) => Ok(Json(json!({"status": "deleted"}))),
        Err(DbError::NotFound(h)) => Err(api_error(
            StatusCode::NOT_FOUND,
            format!("ROM not found for hash: {h}"),
        )),
        Err(e) => Err(api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database error: {e}"),
        )),
    }
}
