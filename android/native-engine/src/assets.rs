//! Validated import of raster manifests produced by the SWF asset tools.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Component, Path};

const MAX_PIXELS: u64 = 16_000_000;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct AssetManifest {
    pub schema_version: u32,
    pub source: String,
    pub source_sha256: String,
    pub bitmap_count: usize,
    pub bitmaps: Vec<BitmapRecord>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct BitmapRecord {
    pub character_id: u16,
    pub format: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub alpha: bool,
    #[serde(default)]
    pub alpha_payload: Option<String>,
    pub source: String,
    pub source_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetManifestError {
    InvalidJson,
    UnsupportedSchema,
    InvalidProvenance,
    InvalidPath,
    InvalidDimensions,
    UnsupportedFormat,
    DuplicateCharacterId,
    CountMismatch,
    InvalidAlphaReference,
}

impl std::fmt::Display for AssetManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AssetManifestError {}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_relative_asset_path(value: &str) -> bool {
    if value.is_empty() || value.contains('\\') || value.contains('\0') {
        return false;
    }
    let path = Path::new(value);
    !path.is_absolute()
        && path.components().all(|part| matches!(part, Component::Normal(_)))
}

impl AssetManifest {
    pub fn from_json(json: &[u8]) -> Result<Self, AssetManifestError> {
        let manifest: Self = serde_json::from_slice(json)
            .map_err(|_| AssetManifestError::InvalidJson)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), AssetManifestError> {
        if self.schema_version != 1 {
            return Err(AssetManifestError::UnsupportedSchema);
        }
        if self.source.is_empty() || !valid_sha256(&self.source_sha256) {
            return Err(AssetManifestError::InvalidProvenance);
        }
        if self.bitmap_count != self.bitmaps.len() {
            return Err(AssetManifestError::CountMismatch);
        }

        let mut ids = BTreeMap::new();
        for bitmap in &self.bitmaps {
            if !ids.insert(bitmap.character_id, ()).is_none() {
                return Err(AssetManifestError::DuplicateCharacterId);
            }
            if bitmap.source != self.source
                || bitmap.source_sha256 != self.source_sha256
                || !valid_sha256(&bitmap.source_sha256)
            {
                return Err(AssetManifestError::InvalidProvenance);
            }
            if !valid_relative_asset_path(&bitmap.path) {
                return Err(AssetManifestError::InvalidPath);
            }
            if bitmap.width == 0 || bitmap.height == 0
                || u64::from(bitmap.width) * u64::from(bitmap.height) > MAX_PIXELS
            {
                return Err(AssetManifestError::InvalidDimensions);
            }
            if bitmap.format != "png" && bitmap.format != "jpeg" {
                return Err(AssetManifestError::UnsupportedFormat);
            }
            if let Some(alpha_path) = &bitmap.alpha_payload {
                if !bitmap.alpha || bitmap.format != "jpeg"
                    || !valid_relative_asset_path(alpha_path)
                {
                    return Err(AssetManifestError::InvalidAlphaReference);
                }
            }
        }
        Ok(())
    }

    pub fn by_character_id(&self) -> BTreeMap<u16, &BitmapRecord> {
        self.bitmaps.iter().map(|record| (record.character_id, record)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_json() -> Vec<u8> {
        br#"{
            "schema_version": 1,
            "source": "house.swf",
            "source_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "bitmap_count": 1,
            "bitmaps": [{
                "character_id": 17,
                "format": "png",
                "path": "character_00017.png",
                "width": 32,
                "height": 16,
                "alpha": false,
                "tag_code": 20,
                "tag_depth": 0,
                "source": "house.swf",
                "source_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }]
        }"#.to_vec()
    }

    #[test]
    fn imports_and_indexes_valid_bitmap_manifest() {
        let manifest = AssetManifest::from_json(&valid_json()).unwrap();
        assert_eq!(manifest.by_character_id()[&17].width, 32);
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        for path in ["../secret.png", "/absolute.png", "folder/../../escape.png"] {
            let mut json = String::from_utf8(valid_json()).unwrap();
            json = json.replace("character_00017.png", path);
            assert_eq!(AssetManifest::from_json(json.as_bytes()), Err(AssetManifestError::InvalidPath));
        }
    }

    #[test]
    fn rejects_duplicate_ids_and_invalid_dimensions() {
        let mut json = String::from_utf8(valid_json()).unwrap();
        json = json.replace("\"bitmap_count\": 1", "\"bitmap_count\": 2");
        let second = json.replace("\"bitmap_count\": 2", "\"bitmap_count\": 2");
        let record = second.split("\"bitmaps\": [").nth(1).unwrap().split("}]").next().unwrap().to_owned();
        let duplicate = second.replace(&format!("{record}}}]"), &format!("{record}}}, {{{record}}}]"));
        assert!(AssetManifest::from_json(duplicate.as_bytes()).is_err());

        let mut invalid = String::from_utf8(valid_json()).unwrap();
        invalid = invalid.replace("\"width\": 32", "\"width\": 0");
        assert_eq!(AssetManifest::from_json(invalid.as_bytes()), Err(AssetManifestError::InvalidDimensions));
    }

    #[test]
    fn rejects_mismatched_source_hash() {
        let mut json = String::from_utf8(valid_json()).unwrap();
        json = json.replace("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(AssetManifest::from_json(json.as_bytes()), Err(AssetManifestError::InvalidProvenance));
    }
}
