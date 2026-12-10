use super::*;

use crate::ModelBlock;
use crate::{VlmError, VlmResult};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) fn err<T>(message: impl Into<String>) -> VlmResult<T> {
    Err(VlmError::Protocol {
        operation: "official builders",
        message: message.into(),
    })
}

pub(crate) fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

pub(crate) fn angle(block: &ModelBlock) -> VlmResult<i32> {
    match block.angle.ok_or_else(|| VlmError::Protocol {
        operation: "official builders",
        message: "snapshot angle is required".into(),
    })? {
        crate::Rotation::Deg0 => Ok(0),
        crate::Rotation::Deg90 => Ok(90),
        crate::Rotation::Deg180 => Ok(180),
        crate::Rotation::Deg270 => Ok(270),
    }
}

pub(crate) fn point_bbox(block: &ModelBlock, size: [f32; 2]) -> VlmResult<[i32; 4]> {
    let bbox = block.bbox.ok_or_else(|| VlmError::Protocol {
        operation: "official builders",
        message: "snapshot bbox is required".into(),
    })?;
    let coordinates = [bbox.left, bbox.top, bbox.right, bbox.bottom];
    if coordinates
        .iter()
        .any(|coordinate| !coordinate.is_finite() || !(0.0..=1.0).contains(coordinate))
    {
        return err("snapshot bbox must be finite and normalized");
    }

    let mut point = [0; 4];
    for (target, (coordinate, dimension)) in point.iter_mut().zip(
        coordinates
            .into_iter()
            .zip([size[0], size[1], size[0], size[1]]),
    ) {
        let value = (coordinate * dimension).trunc();
        if !value.is_finite() || value < i32::MIN as f32 || value > i32::MAX as f32 {
            return err("snapshot geometry is outside point-coordinate range");
        }
        *target = value as i32;
    }
    if point[2] < point[0] {
        point.swap(0, 2);
    }
    if point[3] < point[1] {
        point.swap(1, 3);
    }
    if point[0] == point[2] || point[1] == point[3] {
        return err("empty snapshot geometry");
    }
    Ok(point)
}

pub(crate) fn expected_pixels(points: f32, scale: f32) -> VlmResult<u32> {
    let pixels = (points * scale).ceil();
    if !pixels.is_finite() || pixels <= 0.0 || pixels > u32::MAX as f32 {
        return err("invalid rendered page dimensions");
    }
    Ok(pixels as u32)
}

pub(crate) fn validate_page(
    page: &OfficialBuildPage,
    previous_index: Option<usize>,
) -> VlmResult<()> {
    if previous_index.is_some_and(|index| page.slice_page_idx <= index)
        || !page.render_scale.is_finite()
        || page.render_scale <= 0.0
        || page
            .page_size_points
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return err("invalid official build page");
    }
    let expected_width = expected_pixels(page.page_size_points[0], page.render_scale)?;
    let expected_height = expected_pixels(page.page_size_points[1], page.render_scale)?;
    if page.rgb.width() != expected_width || page.rgb.height() != expected_height {
        return err("RGB snapshot does not match page points and render scale");
    }
    Ok(())
}
