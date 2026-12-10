use super::*;

use crate::Asset;
use crate::{AssetKind, VlmError, VlmResult};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use image::{ColorType, ImageEncoder, RgbImage, codecs::jpeg::JpegEncoder};
use regex::Regex;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) fn crop(
    page: &OfficialBuildPage,
    page_rgb_md5: &md5::Digest,
    tag: &str,
    kind: AssetKind,
    point: [i32; 4],
    assets: &mut BTreeMap<String, Asset>,
    max_asset_bytes: usize,
) -> VlmResult<String> {
    let clamp = |value: f32, maximum: u32, ceil: bool| {
        let value = if ceil { value.ceil() } else { value.floor() };
        value.clamp(0.0, maximum as f32) as u32
    };
    let x0 = clamp(point[0] as f32 * page.render_scale, page.rgb.width(), false);
    let y0 = clamp(
        point[1] as f32 * page.render_scale,
        page.rgb.height(),
        false,
    );
    let x1 = clamp(point[2] as f32 * page.render_scale, page.rgb.width(), true);
    let y1 = clamp(point[3] as f32 * page.render_scale, page.rgb.height(), true);
    if x0 >= x1 || y0 >= y1 {
        return err("empty crop");
    }

    let seed = format!(
        "{}/{:X}_{}_{}_{}_{}_{}",
        tag.to_ascii_lowercase(),
        page_rgb_md5,
        page.slice_page_idx,
        point[0],
        point[1],
        point[2],
        point[3]
    );
    let basename = format!("{}.jpg", sha(seed.as_bytes()));
    let path = format!("images/{basename}");

    if assets.contains_key(&path) {
        return Ok(basename);
    }
    let used = asset_bytes(assets)?;
    let remaining = max_asset_bytes.saturating_sub(used);
    let pixels = (x1 - x0) as usize * (y1 - y0) as usize;
    let raw_bytes = pixels
        .checked_mul(3)
        .ok_or_else(|| VlmError::LimitExceeded {
            resource: "total asset bytes",
            limit: max_asset_bytes as u64,
            actual: u64::MAX,
        })?;
    if raw_bytes > remaining {
        return Err(VlmError::LimitExceeded {
            resource: "total asset bytes",
            limit: max_asset_bytes as u64,
            actual: used.saturating_add(raw_bytes) as u64,
        });
    }
    let image = image::imageops::crop_imm(&page.rgb, x0, y0, x1 - x0, y1 - y0).to_image();
    let data = encode_jpeg(&image, remaining)?;
    assets.insert(
        path.clone(),
        Asset {
            kind,
            relative_path: PathBuf::from(path),
            media_type: "image/jpeg".into(),
            md5: format!("{:x}", md5::compute(&data)),
            data: Bytes::from(data),
        },
    );
    Ok(basename)
}

pub(crate) fn inline_images(
    html: &str,
    assets: &mut BTreeMap<String, Asset>,
    max_asset_bytes: usize,
) -> VlmResult<String> {
    if html.is_empty() || !html.contains("base64,") {
        return Ok(html.into());
    }
    // Python's re.sub is deliberately not tag/boundary scoped.
    let source = Regex::new(r#"src="(data:image/[^"]+)""#).expect("constant regex");
    let data_uri = Regex::new(r"(?s)data:image/([^;]+);base64,(.+)").expect("constant regex");
    let mut replacements = BTreeMap::new();

    for capture in source.captures_iter(html) {
        let uri_match = capture.get(1).expect("data URI capture");
        let uri = uri_match.as_str();
        let Some(parts) = data_uri.captures(uri) else {
            continue;
        };
        let declared = parts[1].to_ascii_lowercase();
        let mut extension = match declared
            .split_once('+')
            .map_or(declared.as_str(), |(kind, _)| kind)
        {
            "jpeg" => "jpg",
            kind => kind,
        }
        .to_owned();
        // Python's b64decode is deliberately permissive here.  Strip what it
        // ignores, then leave malformed padding/forms untouched on failure.
        let encoded: String = parts[2]
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
            .collect();
        let used = asset_bytes(assets)?;
        let remaining = max_asset_bytes.saturating_sub(used);
        let upper = base64_upper_bound(encoded.len()).ok_or_else(|| VlmError::LimitExceeded {
            resource: "total asset bytes",
            limit: max_asset_bytes as u64,
            actual: u64::MAX,
        })?;
        if upper > remaining {
            return Err(VlmError::LimitExceeded {
                resource: "total asset bytes",
                limit: max_asset_bytes as u64,
                actual: used.saturating_add(upper) as u64,
            });
        }
        // Python's base64.b64decode(validate=False) accepts an empty payload
        // after discarding non-base64 bytes (notably `%%%`).
        let Ok(mut data) = STANDARD.decode(&encoded) else {
            continue;
        };
        let mut asset_media_type = format!("image/{declared}");
        let mut path_seed = uri.to_owned();
        if matches!(declared.as_str(), "wmf" | "emf" | "x-wmf" | "x-emf") {
            // ponytail: non-Windows builds use one deterministic JPEG rather than
            // carrying a Windows metafile renderer.
            data = vector_placeholder().to_vec();
            extension = "jpg".into();
            asset_media_type = "image/jpeg".into();
            path_seed = format!("data:image/jpeg;base64,{}", STANDARD.encode(&data));
        }
        let basename = format!("{}.{}", sha(path_seed.as_bytes()), extension);
        let path = format!("images/{basename}");
        if let Some(existing) = assets.get(&path) {
            if existing.data.as_ref() != data {
                return err("inline asset collision");
            }
        } else {
            assets.insert(
                path.clone(),
                Asset {
                    kind: AssetKind::Image,
                    relative_path: PathBuf::from(path),
                    media_type: asset_media_type,
                    md5: format!("{:x}", md5::compute(&data)),
                    data: Bytes::from(data),
                },
            );
        }
        replacements.insert(uri.to_owned(), basename);
    }
    let output = source
        .replace_all(html, |capture: &regex::Captures<'_>| {
            replacements.get(&capture[1]).map_or_else(
                || capture[0].to_owned(),
                |basename| format!("src=\"{basename}\""),
            )
        })
        .into_owned();
    Ok(output)
}

pub(crate) fn base64_upper_bound(len: usize) -> Option<usize> {
    len.checked_add(3)?.checked_div(4)?.checked_mul(3)
}

pub(crate) fn asset_bytes(assets: &BTreeMap<String, Asset>) -> VlmResult<usize> {
    assets.values().try_fold(0usize, |used, asset| {
        used.checked_add(asset.data.len())
            .ok_or_else(|| VlmError::LimitExceeded {
                resource: "total asset bytes",
                limit: usize::MAX as u64,
                actual: u64::MAX,
            })
    })
}

pub(crate) fn encode_jpeg(image: &RgbImage, cap: usize) -> VlmResult<Vec<u8>> {
    let mut output = CappedWriter::new(cap);
    JpegEncoder::new(&mut output)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ColorType::Rgb8.into(),
        )
        .map_err(|error| {
            if output.attempted > cap {
                VlmError::LimitExceeded {
                    resource: "total asset bytes",
                    limit: cap as u64,
                    actual: output.attempted as u64,
                }
            } else {
                VlmError::Protocol {
                    operation: "official builders",
                    message: error.to_string(),
                }
            }
        })?;
    Ok(output.data)
}

pub(crate) struct CappedWriter {
    pub(super) data: Vec<u8>,
    pub(super) cap: usize,
    pub(super) attempted: usize,
}

impl CappedWriter {
    pub(super) fn new(cap: usize) -> Self {
        Self {
            data: Vec::new(),
            cap,
            attempted: 0,
        }
    }
}

impl Write for CappedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.attempted = self.attempted.saturating_add(bytes.len());
        if self.data.len().saturating_add(bytes.len()) > self.cap {
            return Err(io::Error::other("output limit"));
        }
        self.data.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn vector_placeholder() -> &'static [u8] {
    static JPEG: OnceLock<Vec<u8>> = OnceLock::new();
    JPEG.get_or_init(|| {
        encode_jpeg(
            &RgbImage::from_pixel(320, 180, image::Rgb([240, 240, 240])),
            320 * 180 * 3,
        )
        .expect("memory JPEG encoding")
    })
}
