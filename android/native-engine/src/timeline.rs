//! Validated import of extracted SWF animation timelines.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct TimelineManifest {
    pub schema_version: u32,
    pub source: String,
    pub source_sha256: String,
    pub swf_version: u8,
    pub compression: String,
    pub root_timeline: TimelineData,
    pub sprites: Vec<TimelineData>,
    pub sprite_count: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct TimelineData {
    pub sprite_id: Option<u16>,
    pub frame_count: usize,
    pub frames: Vec<TimelineFrame>,
    #[serde(default)]
    pub declared_frame_count: Option<usize>,
    #[serde(default)]
    pub trailing_events: Option<Vec<Value>>,
    #[serde(default)]
    pub trailing_label: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct TimelineFrame {
    pub index: usize,
    #[serde(default)]
    pub label: Option<String>,
    pub events: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineManifestError {
    InvalidJson,
    UnsupportedSchema,
    InvalidProvenance,
    UnsupportedCompression,
    SpriteCountMismatch,
    RootHasSpriteId,
    SpriteMissingId,
    DuplicateSpriteId,
    FrameCountMismatch,
    InvalidFrameSequence,
    InvalidEvent,
}

impl std::fmt::Display for TimelineManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TimelineManifestError {}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_timeline(timeline: &TimelineData) -> Result<(), TimelineManifestError> {
    if timeline.frame_count != timeline.frames.len() {
        return Err(TimelineManifestError::FrameCountMismatch);
    }
    for (position, frame) in timeline.frames.iter().enumerate() {
        if frame.index != position + 1 {
            return Err(TimelineManifestError::InvalidFrameSequence);
        }
        for event in &frame.events {
            let kind = event.get("type").and_then(Value::as_str);
            let depth = event.get("depth").and_then(Value::as_u64);
            if depth.is_none() || depth.unwrap() > u16::MAX as u64 {
                return Err(TimelineManifestError::InvalidEvent);
            }
            match kind {
                Some("place") => {
                    if let Some(character_id) = event.get("character_id") {
                        if character_id.as_u64().is_none_or(|id| id > u16::MAX as u64) {
                            return Err(TimelineManifestError::InvalidEvent);
                        }
                    }
                }
                Some("remove") => {}
                _ => return Err(TimelineManifestError::InvalidEvent),
            }
        }
    }
    Ok(())
}

impl TimelineManifest {
    pub fn from_json(json: &[u8]) -> Result<Self, TimelineManifestError> {
        let manifest: Self = serde_json::from_slice(json)
            .map_err(|_| TimelineManifestError::InvalidJson)?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), TimelineManifestError> {
        if self.schema_version != 1 {
            return Err(TimelineManifestError::UnsupportedSchema);
        }
        if self.source.is_empty() || !valid_hash(&self.source_sha256) {
            return Err(TimelineManifestError::InvalidProvenance);
        }
        if !matches!(self.compression.as_str(), "none" | "zlib" | "lzma") {
            return Err(TimelineManifestError::UnsupportedCompression);
        }
        if self.root_timeline.sprite_id.is_some() {
            return Err(TimelineManifestError::RootHasSpriteId);
        }
        if self.sprite_count != self.sprites.len() {
            return Err(TimelineManifestError::SpriteCountMismatch);
        }
        validate_timeline(&self.root_timeline)?;

        let mut ids = BTreeSet::new();
        for sprite in &self.sprites {
            let id = sprite.sprite_id.ok_or(TimelineManifestError::SpriteMissingId)?;
            if !ids.insert(id) {
                return Err(TimelineManifestError::DuplicateSpriteId);
            }
            validate_timeline(sprite)?;
        }
        Ok(())
    }

    pub fn sprite(&self, sprite_id: u16) -> Option<&TimelineData> {
        self.sprites.iter().find(|sprite| sprite.sprite_id == Some(sprite_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_json() -> Vec<u8> {
        br#"{
            "schema_version": 1,
            "source": "mech.swf",
            "source_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "swf_version": 10,
            "compression": "zlib",
            "root_timeline": {
                "sprite_id": null,
                "frame_count": 1,
                "frames": [{"index": 1, "label": null, "events": [
                    {"type": "place", "depth": 2, "character_id": 44}
                ]}]
            },
            "sprites": [{
                "sprite_id": 90,
                "frame_count": 1,
                "declared_frame_count": 1,
                "frames": [{"index": 1, "label": "idle", "events": [
                    {"type": "remove", "depth": 3}
                ]}]
            }],
            "sprite_count": 1
        }"#.to_vec()
    }

    #[test]
    fn imports_and_indexes_nested_sprite_timeline() {
        let manifest = TimelineManifest::from_json(&valid_json()).unwrap();
        assert_eq!(manifest.sprite(90).unwrap().frames[0].label.as_deref(), Some("idle"));
    }

    #[test]
    fn rejects_duplicate_sprite_ids_and_bad_frame_sequence() {
        let mut value: Value = serde_json::from_slice(&valid_json()).unwrap();
        let duplicate = value["sprites"][0].clone();
        value["sprites"].as_array_mut().unwrap().push(duplicate);
        value["sprite_count"] = Value::from(2);
        let encoded = serde_json::to_vec(&value).unwrap();
        assert_eq!(TimelineManifest::from_json(&encoded), Err(TimelineManifestError::DuplicateSpriteId));

        let mut value: Value = serde_json::from_slice(&valid_json()).unwrap();
        value["root_timeline"]["frames"][0]["index"] = Value::from(2);
        assert_eq!(TimelineManifest::from_json(&serde_json::to_vec(&value).unwrap()),
                   Err(TimelineManifestError::InvalidFrameSequence));
    }

    #[test]
    fn rejects_invalid_event_and_provenance() {
        let mut value: Value = serde_json::from_slice(&valid_json()).unwrap();
        value["root_timeline"]["frames"][0]["events"][0]["depth"] = Value::from(70000);
        assert_eq!(TimelineManifest::from_json(&serde_json::to_vec(&value).unwrap()),
                   Err(TimelineManifestError::InvalidEvent));

        let mut value: Value = serde_json::from_slice(&valid_json()).unwrap();
        value["source_sha256"] = Value::from("bad");
        assert_eq!(TimelineManifest::from_json(&serde_json::to_vec(&value).unwrap()),
                   Err(TimelineManifestError::InvalidProvenance));
    }
}
