use crate::{Error, Result, common::check};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use rand_core::{OsRng, RngCore};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

const MAX_BYTES: usize = 8 * 1024 * 1024;

pub fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn verify(directory: &Path, key: &str) -> Result<()> {
    check(
        valid_key(key) && directory.join(format!("{key}.jpg")).is_file(),
        "photo_invalid",
    )
}

fn encode(image: &image::DynamicImage, limit: u32, quality: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let resized = if image.width() > limit || image.height() > limit {
        image.thumbnail(limit, limit).to_rgb8()
    } else {
        image.to_rgb8()
    };
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(&resized)
        .map_err(|_| Error::Code("photo_invalid"))?;
    Ok(bytes)
}

fn store(directory: &Path, content: String) -> Result<String> {
    check(content.len() <= MAX_BYTES.div_ceil(3) * 4, "photo_large")?;
    let bytes = STANDARD
        .decode(content)
        .map_err(|_| Error::Code("photo_invalid"))?;
    check(bytes.len() <= MAX_BYTES, "photo_large")?;
    let format = image::guess_format(&bytes).map_err(|_| Error::Code("photo_invalid"))?;
    check(
        matches!(
            format,
            ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
        ),
        "photo_invalid",
    )?;
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let (w, h) = ImageReader::with_format(Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|_| Error::Code("photo_invalid"))?;
    check(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 24_000_000,
        "photo_large",
    )?;
    let decoded = reader.decode().map_err(|_| Error::Code("photo_invalid"))?;
    let full = encode(&decoded, 1600, 88)?;
    let thumb = encode(&decoded, 300, 82)?;
    let key = format!("{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64());
    for (suffix, bytes) in [(".jpg", full), ("-thumb.jpg", thumb)] {
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(&bytes)?;
        file.persist_noclobber(directory.join(format!("{key}{suffix}")))
            .map_err(|e| Error::Io(e.error))?;
    }
    Ok(key)
}

pub async fn upload(directory: &Path, content: String) -> Result<String> {
    let directory = directory.to_owned();
    tokio::task::spawn_blocking(move || store(&directory, content))
        .await
        .map_err(|_| Error::Code("photo_invalid"))?
}

pub fn load(directory: &Path, data: &Value) -> Result<Value> {
    let keys = data["keys"].as_array().ok_or(Error::Code("invalid"))?;
    let original = data["full"] == true;
    check(keys.len() <= if original { 1 } else { 80 }, "invalid")?;
    let mut result = json!({});
    for key in keys {
        let key = key.as_str().ok_or(Error::Code("invalid"))?;
        check(valid_key(key), "photo_invalid")?;
        let path = directory.join(if original {
            format!("{key}.jpg")
        } else {
            format!("{key}-thumb.jpg")
        });
        if let Ok(bytes) = fs::read(path) {
            result[key] = json!(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)));
        }
    }
    Ok(result)
}
