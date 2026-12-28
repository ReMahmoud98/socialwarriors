//! On-device save manager for multiple local empire profiles.

use crate::LegacySave;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_PROFILE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Serialize)]
pub struct SaveSummary {
    pub player_id: String,
    pub empire_name: String,
    pub level: i64,
    pub xp: i64,
    pub last_logged_in: i64,
}

#[derive(Clone, Debug)]
pub struct SaveStore {
    root: PathBuf,
}

impl SaveStore {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)
            .map_err(|error| format!("Could not create local save folder: {error}"))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Result<Vec<SaveSummary>, String> {
        let mut summaries = Vec::new();
        let entries = fs::read_dir(&self.root)
            .map_err(|error| format!("Could not read local save folder: {error}"))?;

        for entry in entries {
            let entry = entry.map_err(|error| format!("Could not read save entry: {error}"))?;
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let file_name = path.file_name().and_then(|value| value.to_str()).unwrap_or_default();
            if !file_name.ends_with(".save.json") {
                continue;
            }

            let encoded = fs::read_to_string(&path)
                .map_err(|error| format!("Could not read save {}: {error}", path.display()))?;
            let save = LegacySave::from_json(&encoded)
                .map_err(|error| format!("Could not load save {}: {error}", path.display()))?;
            if let Some(summary) = summarize(&save) {
                summaries.push(summary);
            }
        }

        summaries.sort_by(|left, right| {
            right
                .last_logged_in
                .cmp(&left.last_logged_in)
                .then_with(|| left.empire_name.cmp(&right.empire_name))
        });
        Ok(summaries)
    }

    pub fn load(&self, player_id: &str) -> Result<LegacySave, String> {
        validate_player_id(player_id)?;
        let path = self.save_path(player_id);
        let encoded = fs::read_to_string(&path)
            .map_err(|error| format!("Could not read local save: {error}"))?;
        let mut save = LegacySave::from_json(&encoded)?;

        if save.player_id() != Some(player_id) {
            return Err("Save file ID does not match the profile ID".to_owned());
        }
        // Re-save after migration so the next start is a direct load.
        save.write_atomic(path)?;
        Ok(save)
    }

    pub fn create_new(
        &self,
        initial_village_json: &str,
        timestamp: i64,
        empire_name: Option<&str>,
    ) -> Result<LegacySave, String> {
        let player_id = self.generate_player_id(timestamp);
        let mut save = LegacySave::from_initial_template(
            initial_village_json,
            &player_id,
            timestamp,
        )?;

        if let Some(name) = empire_name {
            let clean = name.trim();
            if !clean.is_empty() {
                let player_info = save
                    .as_value_mut()
                    .get_mut("playerInfo")
                    .and_then(serde_json::Value::as_object_mut)
                    .ok_or_else(|| "Initial save is missing playerInfo".to_owned())?;
                player_info.insert("name".to_owned(), serde_json::json!(clean));
            }
        }

        self.persist(&save)?;
        Ok(save)
    }

    pub fn persist(&self, save: &LegacySave) -> Result<(), String> {
        let player_id = save
            .player_id()
            .ok_or_else(|| "Save does not contain a local player ID".to_owned())?;
        validate_player_id(player_id)?;
        save.write_atomic(self.save_path(player_id))
    }

    fn save_path(&self, player_id: &str) -> PathBuf {
        self.root.join(format!("{player_id}.save.json"))
    }

    fn generate_player_id(&self, timestamp: i64) -> String {
        loop {
            let counter = NEXT_PROFILE_ID.fetch_add(1, Ordering::Relaxed);
            let id = format!("local-{timestamp}-{}-{counter}", std::process::id());
            if !self.save_path(&id).exists() {
                return id;
            }
        }
    }
}

fn summarize(save: &LegacySave) -> Option<SaveSummary> {
    let root = save.as_value();
    let player_id = save.player_id()?.to_owned();
    let player = root.get("playerInfo")?;
    let name = player
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Empire")
        .to_owned();
    let default_map = player
        .get("default_map")
        .and_then(as_usize)
        .unwrap_or(0);
    let map = root.get("maps")?.as_array()?.get(default_map)?;
    let xp = map.get("xp").and_then(as_i64).unwrap_or(0);
    let level = map.get("level").and_then(as_i64).unwrap_or(1);
    let last_logged_in = player.get("last_logged_in").and_then(as_i64).unwrap_or(0);
    Some(SaveSummary {
        player_id,
        empire_name: name,
        level,
        xp,
        last_logged_in,
    })
}

fn validate_player_id(player_id: &str) -> Result<(), String> {
    if player_id.is_empty()
        || player_id.len() > 80
        || !player_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err("Invalid local profile ID".to_owned());
    }
    Ok(())
}

fn as_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
}

fn as_usize(value: &serde_json::Value) -> Option<usize> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .or_else(|| value.as_str().and_then(|text| text.parse::<usize>().ok()))
}
