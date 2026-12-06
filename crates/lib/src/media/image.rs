use anyhow::Context;
use base64::Engine;
use std::fs;
use std::path::Path;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
/// Output file format for converted images.
pub enum ImageOutputFormat {
    /// Lossless PNG.
    Png,
    /// Lossy JPEG (uses the `quality` setting).
    Jpeg,
}

#[derive(Debug, Clone, Default)]
#[non_exhaustive]
/// Counters describing the outcome of a batch image conversion.
pub struct ImageConvertStats {
    /// Number of image files written.
    pub wrote: usize,
    /// Number of records skipped (empty or missing image data).
    pub skipped: usize,
    /// Number of records that failed to decode or write.
    pub errors: usize,
}

#[derive(Debug, Clone, Default)]
#[non_exhaustive]
/// A named base64-encoded image to be converted to a file.
pub struct ImageRecord {
    /// Name used (after sanitizing) as the output file stem.
    pub name: String,
    /// Base64 image data, optionally a `data:` URI.
    pub base64_payload: String,
}

impl ImageRecord {
    /// Creates a record from an output name and base64 image data.
    pub fn new(name: impl Into<String>, base64_payload: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            base64_payload: base64_payload.into(),
        }
    }
}

/// Makes `input` safe as a file name: keeps ASCII alphanumerics, `.`, `_`, `-`,
/// replaces everything else with `_`, and returns `unnamed` if empty.
pub fn sanitize_filename(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return "unnamed".to_string();
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "unnamed".to_string()
    } else {
        out
    }
}

/// Decodes a base64 string, accepting `data:` URIs and missing `=` padding.
pub fn decode_base64_payload(input: &str) -> crate::Result<Vec<u8>> {
    let mut encoded = input.trim().to_string();
    if encoded.starts_with("data:") && encoded.contains(',') {
        let (_, right) = encoded
            .split_once(',')
            .ok_or_else(|| anyhow::anyhow!("invalid data URI"))?;
        encoded = right.to_string();
    }

    match base64::engine::general_purpose::STANDARD.decode(encoded.as_bytes()) {
        Ok(bytes) => Ok(bytes),
        Err(_) => {
            let padding = (4 - (encoded.len() % 4)) % 4;
            if padding > 0 {
                encoded.push_str(&"=".repeat(padding));
            }
            base64::engine::general_purpose::STANDARD
                .decode(encoded.as_bytes())
                .map_err(|e| crate::Error::Parse(format!("failed to decode base64 payload: {e}")))
        }
    }
}

/// Decodes each record and writes it to `outdir` in the given format, creating the
/// directory if needed; returns counts of written, skipped and failed records.
pub fn convert_base64_records_to_images(
    records: &[ImageRecord],
    outdir: &str,
    format: ImageOutputFormat,
    quality: u8,
    verbose: bool,
) -> crate::Result<ImageConvertStats> {
    let mut stats = ImageConvertStats::default();
    fs::create_dir_all(outdir)
        .with_context(|| format!("failed to create image output directory: {outdir}"))?;

    for (idx, rec) in records.iter().enumerate() {
        if rec.base64_payload.trim().is_empty() {
            stats.skipped += 1;
            continue;
        }

        let base = sanitize_filename(&rec.name);
        let raw_bytes = match decode_base64_payload(&rec.base64_payload) {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("[{idx}] Failed decoding base64 for '{}': {err}", rec.name);
                stats.errors += 1;
                continue;
            }
        };

        let img = match image::load_from_memory(&raw_bytes) {
            Ok(decoded) => decoded,
            Err(err) => {
                eprintln!("[{idx}] Failed loading image for '{}': {err}", rec.name);
                stats.errors += 1;
                continue;
            }
        };

        let (ext, out_path) = match format {
            ImageOutputFormat::Png => {
                let out = Path::new(outdir).join(format!("{base}.png"));
                ("png", out)
            }
            ImageOutputFormat::Jpeg => {
                let out = Path::new(outdir).join(format!("{base}.jpg"));
                ("jpg", out)
            }
        };

        let save_result = match format {
            ImageOutputFormat::Png => {
                let normalized = if matches!(
                    img.color(),
                    image::ColorType::Rgb8 | image::ColorType::Rgba8
                ) {
                    img
                } else {
                    image::DynamicImage::ImageRgba8(img.to_rgba8())
                };
                normalized.save_with_format(&out_path, image::ImageFormat::Png)
            }
            ImageOutputFormat::Jpeg => {
                let rgb = img.to_rgb8();
                let mut out_file = match fs::File::create(&out_path) {
                    Ok(f) => f,
                    Err(err) => {
                        eprintln!("[{idx}] Failed creating output for '{}': {err}", rec.name);
                        stats.errors += 1;
                        continue;
                    }
                };
                let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
                    &mut out_file,
                    quality.max(1),
                );
                encoder.encode_image(&image::DynamicImage::ImageRgb8(rgb))
            }
        };

        if let Err(err) = save_result {
            eprintln!(
                "[{idx}] Failed saving {ext} image for '{}': {err}",
                rec.name
            );
            stats.errors += 1;
            continue;
        }

        stats.wrote += 1;
        if verbose {
            println!("Wrote: {}", out_path.display());
        }
    }

    Ok(stats)
}
