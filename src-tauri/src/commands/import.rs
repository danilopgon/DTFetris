use crate::domain::assets::{inspect_asset, EMPTY_ARTWORK_ERROR, MAX_ASSET_BYTES};
use crate::domain::design::{is_design_cm, DesignInput, ImageFormat};
use std::path::{Path, PathBuf};
use tauri::Manager;
use uuid::Uuid;

// ─── Error codes ────────────────────────────────────────────────────────────

/// Stable error codes returned to the frontend.
/// The UI is responsible for mapping these to Spanish user-facing messages.
#[derive(Debug, PartialEq)]
pub enum ImportError {
    InvalidFormat,
    InvalidDimensions,
    FileNotFound,
    CopyFailed,
    EmptyArtwork,
    MetadataFailed,
}

impl ImportError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InvalidFormat => "invalid_format",
            Self::InvalidDimensions => "invalid_dimensions",
            Self::FileNotFound => "file_not_found",
            Self::CopyFailed => "copy_failed",
            Self::EmptyArtwork => "empty_artwork",
            Self::MetadataFailed => "metadata_failed",
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ─── Image format detection ──────────────────────────────────────────────────

fn detect_format(path: &Path) -> Result<ImageFormat, ImportError> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("png") => Ok(ImageFormat::Png),
        Some("svg") => Ok(ImageFormat::Svg),
        _ => Err(ImportError::InvalidFormat),
    }
}

// ─── Validation ──────────────────────────────────────────────────────────────

fn validate_dimensions(width_cm: f64, height_cm: f64) -> Result<(), ImportError> {
    if !is_design_cm(width_cm) || !is_design_cm(height_cm) {
        return Err(ImportError::InvalidDimensions);
    }
    Ok(())
}

// ─── Core import function (testable without Tauri AppHandle) ─────────────────

/// Import a design into `dest_dir/design-assets/{uuid}.{ext}`.
/// Returns the complete `DesignInput` on success.
/// Any partial copy is cleaned up on failure.
pub fn import_design_into(
    dest_dir: &Path,
    source_path: &str,
    width_cm: f64,
    height_cm: f64,
) -> Result<DesignInput, ImportError> {
    validate_dimensions(width_cm, height_cm)?;

    let source = Path::new(source_path);

    if !source.exists() {
        return Err(ImportError::FileNotFound);
    }

    let format = detect_format(source)?;
    // Detect visible bounds before copying to avoid partial copy on empty/malformed files.
    let visible_bounds = inspect_asset(source, &format).map_err(|message| {
        if message == EMPTY_ARTWORK_ERROR {
            ImportError::EmptyArtwork
        } else {
            ImportError::MetadataFailed
        }
    })?;

    let original_aspect_ratio = visible_bounds.width_px / visible_bounds.height_px;

    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::Svg => "svg",
    };

    let assets_dir = dest_dir.join("design-assets");
    std::fs::create_dir_all(&assets_dir).map_err(|_| ImportError::CopyFailed)?;

    let file_name = format!("{}.{}", Uuid::new_v4(), ext);
    let dest_path = assets_dir.join(&file_name);

    let mut destination = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&dest_path)
        .map_err(|_| ImportError::CopyFailed)?;
    let copy_result = (|| {
        use std::io::Read;
        let input = std::fs::File::open(source).map_err(|_| ImportError::CopyFailed)?;
        let copied = std::io::copy(&mut input.take(MAX_ASSET_BYTES + 1), &mut destination)
            .map_err(|_| ImportError::CopyFailed)?;
        if copied > MAX_ASSET_BYTES {
            return Err(ImportError::MetadataFailed);
        }
        Ok(())
    })();
    drop(destination);
    // Check the copied bytes too, so a changing source cannot introduce a
    // corrupt/oversized asset between inspection and copy.
    let copy_result = copy_result.and_then(|_| {
        let copied_bounds =
            inspect_asset(&dest_path, &format).map_err(|_| ImportError::MetadataFailed)?;
        if copied_bounds != visible_bounds {
            return Err(ImportError::MetadataFailed);
        }
        Ok(())
    });
    if let Err(error) = copy_result {
        // Only our create_new destination is removed, never a user asset.
        let _ = std::fs::remove_file(&dest_path);
        return Err(error);
    }

    let name = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Diseño")
        .to_string();

    let image_path = dest_path.to_string_lossy().into_owned();

    Ok(DesignInput {
        id: Uuid::new_v4().to_string(),
        name,
        image_path,
        width_cm,
        height_cm,
        format,
        visible_bounds,
        original_aspect_ratio,
        quantity: 1,
        can_rotate: true,
        color_override: None,
    })
}

/// Stores an in-memory PNG (e.g. a logo cropped from a larger PNG) as a new private
/// asset and builds its design. Metadata is rescanned from the written file.
pub fn import_rgba_into(
    dest_dir: &Path,
    image: &image::RgbaImage,
    name: &str,
    width_cm: f64,
    height_cm: f64,
) -> Result<DesignInput, ImportError> {
    validate_dimensions(width_cm, height_cm)?;
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .map_err(|_| ImportError::MetadataFailed)?;
    if bytes.len() as u64 > MAX_ASSET_BYTES {
        return Err(ImportError::MetadataFailed);
    }
    let assets_dir = dest_dir.join("design-assets");
    std::fs::create_dir_all(&assets_dir).map_err(|_| ImportError::CopyFailed)?;
    let dest_path = assets_dir.join(format!("{}.png", Uuid::new_v4()));
    let written = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest_path)
            .map_err(|_| ImportError::CopyFailed)?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| ImportError::CopyFailed)
    })();
    let visible_bounds = written.and_then(|_| {
        inspect_asset(&dest_path, &ImageFormat::Png).map_err(|message| {
            if message == EMPTY_ARTWORK_ERROR {
                ImportError::EmptyArtwork
            } else {
                ImportError::MetadataFailed
            }
        })
    });
    let visible_bounds = match visible_bounds {
        Ok(bounds) => bounds,
        Err(error) => {
            let _ = std::fs::remove_file(&dest_path);
            return Err(error);
        }
    };
    Ok(DesignInput {
        id: Uuid::new_v4().to_string(),
        name: name.to_owned(),
        image_path: dest_path.to_string_lossy().into_owned(),
        width_cm,
        height_cm,
        format: ImageFormat::Png,
        original_aspect_ratio: visible_bounds.width_px / visible_bounds.height_px,
        visible_bounds,
        quantity: 1,
        can_rotate: true,
        color_override: None,
    })
}

// ─── Tauri command (thin wrapper that resolves app_data_dir) ─────────────────

#[tauri::command(async)]
pub fn import_design(
    app: tauri::AppHandle,
    source_path: String,
    width_cm: f64,
    height_cm: f64,
) -> Result<DesignInput, String> {
    let dest_dir: PathBuf = app
        .path()
        .app_data_dir()
        .map_err(|_| "copy_failed".to_string())?;

    import_design_into(&dest_dir, &source_path, width_cm, height_cm)
        .map_err(|e| e.as_str().to_string())
}

// ─── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, RgbaImage};
    use std::io::Write;

    #[test]
    fn rgba_import_writes_a_private_png_and_rescans_bounds() {
        let dir = temp_dir();
        let mut img = RgbaImage::new(20, 10);
        for x in 2..18 {
            for y in 3..7 {
                img.put_pixel(x, y, image::Rgba([1, 2, 3, 255]));
            }
        }
        let d = import_rgba_into(&dir, &img, "recorte", 8.0, 4.0).unwrap();
        assert_eq!(d.name, "recorte");
        assert_eq!(
            (d.visible_bounds.x_px, d.visible_bounds.width_px),
            (2.0, 16.0)
        );
        assert_eq!(d.original_aspect_ratio, 4.0);
        let path = Path::new(&d.image_path);
        assert!(path.starts_with(dir.join("design-assets")));
        assert_eq!(image::open(path).unwrap().to_rgba8(), img);
        assert_eq!(
            import_rgba_into(&dir, &RgbaImage::new(4, 4), "vacío", 1.0, 1.0).unwrap_err(),
            ImportError::EmptyArtwork
        );
        assert_eq!(
            import_rgba_into(&dir, &img, "x", 0.0, 1.0).unwrap_err(),
            ImportError::InvalidDimensions
        );
        // Only the successful import remains.
        assert_eq!(
            std::fs::read_dir(dir.join("design-assets"))
                .unwrap()
                .count(),
            1
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shared_svg_policy_maps_unsupported_content_to_stable_metadata_error() {
        let dir = temp_dir();
        for content in [
            "<rect width='5' height='5'/><text>Hola</text>",
            "<image href='data:image/png;base64,AAAA' width='5' height='5'/>",
            "<foreignObject width='5' height='5'/>",
        ] {
            let source = dir.join("unsupported.svg");
            std::fs::write(&source, format!("<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'>{content}</svg>")).unwrap();
            let error = import_design_into(&dir, source.to_str().unwrap(), 5.0, 5.0).unwrap_err();
            assert_eq!(error, ImportError::MetadataFailed);
            assert!(!dir.join("design-assets").exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shared_source_byte_policy_rejects_png_and_svg_without_copying() {
        let dir = temp_dir();
        for name in ["large.png", "large.svg"] {
            let path = dir.join(name);
            std::fs::File::create(&path)
                .unwrap()
                .set_len(crate::domain::assets::MAX_ASSET_BYTES + 1)
                .unwrap();
            assert_eq!(
                import_design_into(&dir, path.to_str().unwrap(), 5.0, 5.0).unwrap_err(),
                ImportError::MetadataFailed
            );
            assert!(!dir.join("design-assets").exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn physical_dimensions_accept_hundredths_and_reject_invalid_precision() {
        for value in [
            0.0,
            -1.0,
            1.501,
            0.001,
            f64::INFINITY,
            f64::NAN,
            u32::MAX as f64 + 1.0,
        ] {
            assert_eq!(
                validate_dimensions(value, 10.0),
                Err(ImportError::InvalidDimensions)
            );
            assert_eq!(
                validate_dimensions(10.0, value),
                Err(ImportError::InvalidDimensions)
            );
        }
        assert_eq!(validate_dimensions(60.0, 100.0), Ok(()));
        assert_eq!(validate_dimensions(2.80, 4.59), Ok(()));
        assert_eq!(validate_dimensions(0.01, 1.5), Ok(()));
    }

    // ── Helpers ────────────────────────────────────────────────────────────

    fn temp_dir() -> std::path::PathBuf {
        let id = Uuid::new_v4().to_string();
        let dir = std::env::temp_dir().join(format!("dtfetris_test_{}", id));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Build a 10×10 RGBA PNG with transparent padding (1 pixel on each side)
    /// and a red visible center (8×8).
    fn create_padded_png(path: &Path) {
        let mut img: RgbaImage = ImageBuffer::from_pixel(10, 10, [0u8, 0, 0, 0].into());
        for y in 1..9u32 {
            for x in 1..9u32 {
                img.put_pixel(x, y, [255, 0, 0, 255].into());
            }
        }
        img.save(path).unwrap();
    }

    /// Build a fully transparent PNG (all alpha = 0).
    fn create_transparent_png(path: &Path) {
        let img: RgbaImage = ImageBuffer::from_pixel(10, 10, [0u8, 0, 0, 0].into());
        img.save(path).unwrap();
    }

    /// Write garbage bytes to simulate a malformed PNG.
    fn create_malformed_png(path: &Path) {
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"not a png file garbage bytes!!").unwrap();
    }

    /// Minimal SVG with a red square surrounded by a transparent viewBox margin.
    fn svg_with_padding() -> &'static str {
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" width="20" height="20">
  <rect x="5" y="5" width="10" height="10" fill="red"/>
</svg>"#
    }

    /// SVG with only a fully transparent rect.
    fn svg_fully_transparent() -> &'static str {
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" width="20" height="20">
  <rect x="0" y="0" width="20" height="20" fill="none" opacity="0"/>
</svg>"#
    }

    // ── Task 2.1: PNG transparent padding — visible bounds ≠ full image ──

    #[test]
    fn png_visible_bounds_exclude_transparent_padding() {
        let dir = temp_dir();
        let png = dir.join("padded.png");
        create_padded_png(&png);

        let dest = temp_dir();
        let result =
            import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0).expect("import succeeds");

        let vb = &result.visible_bounds;
        // The red area starts at x=1, y=1 and is 8×8, so bounds should NOT be the full 10×10.
        assert_eq!(
            vb.x_px, 1.0,
            "visible x starts after 1px transparent border"
        );
        assert_eq!(
            vb.y_px, 1.0,
            "visible y starts after 1px transparent border"
        );
        assert_eq!(vb.width_px, 8.0, "visible width excludes padding");
        assert_eq!(vb.height_px, 8.0, "visible height excludes padding");
        assert_eq!(vb.source_width_px, 10.0, "source width is full image");
        assert_eq!(vb.source_height_px, 10.0, "source height is full image");

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: Fully transparent PNG → empty_artwork error ────────────

    #[test]
    fn fully_transparent_png_returns_empty_artwork_error() {
        let dir = temp_dir();
        let png = dir.join("transparent.png");
        create_transparent_png(&png);

        let dest = temp_dir();
        let result = import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::EmptyArtwork,
            "fully transparent PNG must return empty_artwork"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: Unsupported file extension → invalid_format ────────────

    #[test]
    fn unsupported_extension_returns_invalid_format_error() {
        let dir = temp_dir();
        let txt = dir.join("design.jpg");
        std::fs::write(&txt, b"fake jpg content").unwrap();

        let dest = temp_dir();
        let result = import_design_into(&dest, txt.to_str().unwrap(), 10.0, 8.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::InvalidFormat,
            "jpg extension must return invalid_format"
        );

        // Also test .txt
        let txt2 = dir.join("design.txt");
        std::fs::write(&txt2, b"not an image").unwrap();
        let result2 = import_design_into(&dest, txt2.to_str().unwrap(), 10.0, 8.0);
        assert_eq!(result2.unwrap_err(), ImportError::InvalidFormat);

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: Malformed / unreadable file → appropriate error ────────

    #[test]
    fn malformed_png_returns_metadata_failed_error() {
        let dir = temp_dir();
        let png = dir.join("malformed.png");
        create_malformed_png(&png);

        let dest = temp_dir();
        let result = import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::MetadataFailed,
            "malformed PNG must return metadata_failed"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    #[test]
    fn missing_file_returns_file_not_found_error() {
        let dest = temp_dir();
        let result = import_design_into(&dest, "/nonexistent/path/design.png", 10.0, 8.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::FileNotFound,
            "missing file must return file_not_found"
        );

        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: Duplicate imports produce distinct copy paths ──────────

    #[test]
    fn duplicate_imports_produce_distinct_copy_paths() {
        let dir = temp_dir();
        let png = dir.join("logo.png");
        create_padded_png(&png);

        let dest = temp_dir();
        let first =
            import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0).expect("first import");
        let second =
            import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0).expect("second import");

        assert_ne!(
            first.image_path, second.image_path,
            "duplicate imports must produce distinct copy paths"
        );
        assert_ne!(
            first.id, second.id,
            "duplicate imports must produce distinct IDs"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: SVG with surrounding whitespace → visible bounds detected

    #[test]
    fn svg_visible_bounds_exclude_transparent_padding() {
        let dir = temp_dir();
        let svg_path = dir.join("padded.svg");
        std::fs::write(&svg_path, svg_with_padding()).unwrap();

        let dest = temp_dir();
        let result = import_design_into(&dest, svg_path.to_str().unwrap(), 10.0, 10.0)
            .expect("SVG import succeeds");

        let vb = &result.visible_bounds;
        // The red rect is at x=5..15, y=5..15 in a 20×20 SVG.
        assert_eq!(
            vb.source_width_px, 4700.0,
            "source width is the high-resolution metadata raster"
        );
        assert_eq!(
            vb.source_height_px, 4700.0,
            "source height is the high-resolution metadata raster"
        );
        // Visible content starts at x=5, y=5 and is 10×10.
        assert_eq!(
            vb.x_px, 1175.0,
            "SVG visible x starts at scaled rect position"
        );
        assert_eq!(
            vb.y_px, 1175.0,
            "SVG visible y starts at scaled rect position"
        );
        assert_eq!(
            vb.width_px, 2350.0,
            "SVG visible width matches scaled rect width"
        );
        assert_eq!(
            vb.height_px, 2350.0,
            "SVG visible height matches scaled rect height"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    #[test]
    fn fully_transparent_svg_returns_empty_artwork_error() {
        let dir = temp_dir();
        let svg_path = dir.join("transparent.svg");
        std::fs::write(&svg_path, svg_fully_transparent()).unwrap();

        let dest = temp_dir();
        let result = import_design_into(&dest, svg_path.to_str().unwrap(), 10.0, 10.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::EmptyArtwork,
            "fully transparent SVG must return empty_artwork"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: Zero or negative widthCm/heightCm → invalid_dimensions ─

    #[test]
    fn zero_width_cm_returns_invalid_dimensions_error() {
        let dir = temp_dir();
        let png = dir.join("logo.png");
        create_padded_png(&png);

        let dest = temp_dir();
        let result = import_design_into(&dest, png.to_str().unwrap(), 0.0, 8.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::InvalidDimensions,
            "zero widthCm must return invalid_dimensions"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    #[test]
    fn negative_height_cm_returns_invalid_dimensions_error() {
        let dir = temp_dir();
        let png = dir.join("logo.png");
        create_padded_png(&png);

        let dest = temp_dir();
        let result = import_design_into(&dest, png.to_str().unwrap(), 10.0, -1.0);

        assert_eq!(
            result.unwrap_err(),
            ImportError::InvalidDimensions,
            "negative heightCm must return invalid_dimensions"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.1: No partial copy remains after a failed import ──────────

    #[test]
    fn no_copy_file_exists_when_import_fails_due_to_empty_artwork() {
        let dir = temp_dir();
        let png = dir.join("transparent.png");
        create_transparent_png(&png);

        let dest = temp_dir();
        let _ = import_design_into(&dest, png.to_str().unwrap(), 10.0, 8.0);

        let assets_dir = dest.join("design-assets");
        let orphan_count = if assets_dir.exists() {
            std::fs::read_dir(&assets_dir)
                .map(|entries| entries.count())
                .unwrap_or(0)
        } else {
            0
        };
        assert_eq!(
            orphan_count, 0,
            "no orphan copy should exist after failed import"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dest).ok();
    }

    // ── Task 2.2: DesignInput camelCase serialization covers new fields ───

    #[test]
    fn design_input_with_new_fields_serializes_camel_case() {
        use crate::domain::design::{DesignInput, ImageFormat, VisibleBounds};
        use serde_json::json;

        let design = DesignInput {
            id: "d1".to_string(),
            name: "Test".to_string(),
            image_path: "/app/design-assets/abc.png".to_string(),
            width_cm: 10.0,
            height_cm: 8.0,
            format: ImageFormat::Png,
            visible_bounds: VisibleBounds {
                x_px: 1.0,
                y_px: 1.0,
                width_px: 8.0,
                height_px: 8.0,
                source_width_px: 10.0,
                source_height_px: 10.0,
            },
            original_aspect_ratio: 1.0,
            quantity: 1,
            can_rotate: true,
            color_override: None,
        };

        let value = serde_json::to_value(&design).expect("serializes");

        assert_eq!(
            value["format"],
            json!("png"),
            "format key must be camelCase"
        );
        assert!(
            value.get("visibleBounds").is_some(),
            "visibleBounds key must be present"
        );
        assert_eq!(
            value["visibleBounds"]["xPx"],
            json!(1.0),
            "nested field xPx must be camelCase"
        );
        assert_eq!(
            value["visibleBounds"]["widthPx"],
            json!(8.0),
            "nested field widthPx must be camelCase"
        );
        assert_eq!(
            value["visibleBounds"]["sourceWidthPx"],
            json!(10.0),
            "nested field sourceWidthPx must be camelCase"
        );
        assert_eq!(
            value["originalAspectRatio"],
            json!(1.0),
            "originalAspectRatio must be camelCase"
        );
    }

    // ── Error code strings match the stable contract ──────────────────────

    #[test]
    fn import_error_codes_match_stable_contract() {
        assert_eq!(ImportError::InvalidFormat.as_str(), "invalid_format");
        assert_eq!(
            ImportError::InvalidDimensions.as_str(),
            "invalid_dimensions"
        );
        assert_eq!(ImportError::FileNotFound.as_str(), "file_not_found");
        assert_eq!(ImportError::CopyFailed.as_str(), "copy_failed");
        assert_eq!(ImportError::EmptyArtwork.as_str(), "empty_artwork");
        assert_eq!(ImportError::MetadataFailed.as_str(), "metadata_failed");
    }
}
