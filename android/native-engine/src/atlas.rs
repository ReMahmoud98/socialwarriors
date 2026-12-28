//! Deterministic texture-atlas layout planning for the Android renderer.
//! This module packs metadata rectangles; the platform host performs actual pixel uploads.

use crate::assets::AssetManifest;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AtlasLayout {
    pub max_texture_size: u32,
    pub padding: u32,
    pub pages: Vec<AtlasPage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AtlasPage {
    pub width: u32,
    pub height: u32,
    pub regions: Vec<AtlasRegion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AtlasRegion {
    pub character_id: u16,
    pub path: String,
    pub alpha_payload: Option<String>,
    pub format: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtlasError {
    InvalidTextureLimit,
    SpriteTooLarge(u16),
    ArithmeticOverflow,
    InvalidManifest,
    Serialization,
}

impl std::fmt::Display for AtlasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AtlasError {}

/// Parse an extracted bitmap manifest and return a JSON atlas layout for the Android host.
pub fn pack_manifest_json(
    manifest_json: &[u8],
    max_texture_size: u32,
    padding: u32,
) -> Result<Vec<u8>, AtlasError> {
    let manifest = AssetManifest::from_json(manifest_json)
        .map_err(|_| AtlasError::InvalidManifest)?;
    let layout = pack_atlas(&manifest, max_texture_size, padding)?;
    serde_json::to_vec(&layout).map_err(|_| AtlasError::Serialization)
}

#[derive(Clone, Copy)]
struct PendingRegion<'a> {
    record: &'a crate::assets::BitmapRecord,
}

fn next_page_dimension(value: u32, maximum: u32) -> Result<u32, AtlasError> {
    let value = value.max(1);
    let power = value.checked_next_power_of_two().ok_or(AtlasError::ArithmeticOverflow)?;
    if power > maximum {
        return Err(AtlasError::ArithmeticOverflow);
    }
    Ok(power)
}

/// Pack validated bitmap records into deterministic shelf-packed atlas pages.
///
/// The texture limit must be a power of two in [64, 16384]. Each sprite receives
/// a transparent padding border to reduce sampling bleed at atlas edges.
pub fn pack_atlas(
    manifest: &AssetManifest,
    max_texture_size: u32,
    padding: u32,
) -> Result<AtlasLayout, AtlasError> {
    if !(64..=16384).contains(&max_texture_size) || !max_texture_size.is_power_of_two() {
        return Err(AtlasError::InvalidTextureLimit);
    }

    let mut pending: Vec<_> = manifest.bitmaps.iter()
        .map(|record| PendingRegion { record })
        .collect();
    pending.sort_by(|a, b| {
        b.record.height.cmp(&a.record.height)
            .then(b.record.width.cmp(&a.record.width))
            .then(a.record.character_id.cmp(&b.record.character_id))
    });

    let mut pages = Vec::new();
    let mut regions = Vec::new();
    let mut x = 0u32;
    let mut y = 0u32;
    let mut row_height = 0u32;
    let mut used_right = 0u32;
    let mut used_bottom = 0u32;

    let finish_page = |regions: &mut Vec<AtlasRegion>, pages: &mut Vec<AtlasPage>,
                       used_right: u32, used_bottom: u32| -> Result<(), AtlasError> {
        if regions.is_empty() {
            return Ok(());
        }
        pages.push(AtlasPage {
            width: next_page_dimension(used_right, max_texture_size)?,
            height: next_page_dimension(used_bottom, max_texture_size)?,
            regions: std::mem::take(regions),
        });
        Ok(())
    };

    for item in pending {
        let record = item.record;
        let border = padding.checked_mul(2).ok_or(AtlasError::ArithmeticOverflow)?;
        let outer_width = record.width.checked_add(border).ok_or(AtlasError::ArithmeticOverflow)?;
        let outer_height = record.height.checked_add(border).ok_or(AtlasError::ArithmeticOverflow)?;
        if outer_width > max_texture_size || outer_height > max_texture_size {
            return Err(AtlasError::SpriteTooLarge(record.character_id));
        }

        if x.checked_add(outer_width).ok_or(AtlasError::ArithmeticOverflow)? > max_texture_size {
            x = 0;
            y = y.checked_add(row_height).ok_or(AtlasError::ArithmeticOverflow)?;
            row_height = 0;
        }
        if y.checked_add(outer_height).ok_or(AtlasError::ArithmeticOverflow)? > max_texture_size {
            finish_page(&mut regions, &mut pages, used_right, used_bottom)?;
            x = 0;
            y = 0;
            row_height = 0;
            used_right = 0;
            used_bottom = 0;
        }

        regions.push(AtlasRegion {
            character_id: record.character_id,
            path: record.path.clone(),
            alpha_payload: record.alpha_payload.clone(),
            format: record.format.clone(),
            x: x.checked_add(padding).ok_or(AtlasError::ArithmeticOverflow)?,
            y: y.checked_add(padding).ok_or(AtlasError::ArithmeticOverflow)?,
            width: record.width,
            height: record.height,
        });
        x = x.checked_add(outer_width).ok_or(AtlasError::ArithmeticOverflow)?;
        row_height = row_height.max(outer_height);
        used_right = used_right.max(x);
        used_bottom = used_bottom.max(y.checked_add(outer_height).ok_or(AtlasError::ArithmeticOverflow)?);
    }

    finish_page(&mut regions, &mut pages, used_right, used_bottom)?;
    Ok(AtlasLayout { max_texture_size, padding, pages })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{AssetManifest, BitmapRecord};

    fn manifest(records: Vec<BitmapRecord>) -> AssetManifest {
        AssetManifest {
            schema_version: 1,
            source: "atlas.swf".to_owned(),
            source_sha256: "a".repeat(64),
            bitmap_count: records.len(),
            bitmaps: records,
        }
    }

    fn bitmap(id: u16, width: u32, height: u32) -> BitmapRecord {
        BitmapRecord {
            character_id: id,
            format: "png".to_owned(),
            path: format!("sprite_{id}.png"),
            width,
            height,
            alpha: false,
            alpha_payload: None,
            source: "atlas.swf".to_owned(),
            source_sha256: "a".repeat(64),
        }
    }

    #[test]
    fn packs_regions_deterministically_with_padding() {
        let source = manifest(vec![bitmap(2, 20, 10), bitmap(1, 12, 30)]);
        let layout = pack_atlas(&source, 128, 2).unwrap();
        assert_eq!(layout.pages.len(), 1);
        assert_eq!(layout.pages[0].regions[0].character_id, 1);
        assert_eq!(layout.pages[0].regions[0].x, 2);
        assert_eq!(layout.pages[0].regions[0].y, 2);
        assert!(layout.pages[0].width.is_power_of_two());
        assert!(layout.pages[0].height.is_power_of_two());
    }

    #[test]
    fn creates_multiple_pages_and_rejects_oversized_sprites() {
        let source = manifest(vec![bitmap(1, 60, 60), bitmap(2, 60, 60), bitmap(3, 60, 60)]);
        let layout = pack_atlas(&source, 64, 2).unwrap();
        assert_eq!(layout.pages.len(), 3);
        let oversized = manifest(vec![bitmap(4, 64, 64)]);
        assert_eq!(pack_atlas(&oversized, 64, 1), Err(AtlasError::SpriteTooLarge(4)));
    }

    #[test]
    fn rejects_non_power_of_two_texture_limits() {
        let source = manifest(vec![bitmap(1, 10, 10)]);
        assert_eq!(pack_atlas(&source, 100, 2), Err(AtlasError::InvalidTextureLimit));
    }
}
