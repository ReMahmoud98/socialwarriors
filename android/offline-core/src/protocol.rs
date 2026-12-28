//! Compatibility structures for the legacy Flash client's local API contract.
//! This is a protocol adapter, not a network client: all responses are built locally.

use crate::LegacySave;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DYNAMIC_PREFIX: &str = "/dynamic/menvswomen/srvsexwars/";
pub const STATIC_PREFIX: &str = "/static/socialwars/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicEndpoint {
    TrackGameStatus,
    GetGameConfig,
    GetPlayerInfo,
    SyncErrorTrack,
    Command,
    AllianceStub,
    NullStub,
    Health,
}

impl DynamicEndpoint {
    pub fn from_path(path: &str) -> Option<Self> {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if path == "/null" {
            return Some(Self::NullStub);
        }
        if path == "/health" {
            return Some(Self::Health);
        }
        let suffix = path.strip_prefix(DYNAMIC_PREFIX)?;
        match suffix {
            "track_game_status.php" => Some(Self::TrackGameStatus),
            "get_game_config.php" => Some(Self::GetGameConfig),
            "get_player_info.php" => Some(Self::GetPlayerInfo),
            "sync_error_track.php" => Some(Self::SyncErrorTrack),
            "command.php" => Some(Self::Command),
            "alliance/" | "alliance" => Some(Self::AllianceStub),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FlashCommandBatch {
    #[serde(default)]
    pub first_number: Value,
    #[serde(rename = "publishActions", default)]
    pub publish_actions: Value,
    #[serde(rename = "ts", default)]
    pub timestamp: Value,
    #[serde(default)]
    pub tries: Value,
    #[serde(rename = "accessToken", default)]
    pub access_token: Value,
    #[serde(default)]
    pub commands: Vec<Vec<Value>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CommandBatchResult {
    pub processed: usize,
    pub applied: usize,
    pub unsupported: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerSnapshot {
    pub result: &'static str,
    pub processed_errors: usize,
    pub timestamp: i64,
    #[serde(rename = "playerInfo")]
    pub player_info: Value,
    pub map: Value,
    #[serde(rename = "privateState")]
    pub private_state: Value,
    pub neighbors: Vec<Value>,
}

pub fn parse_flash_command_payload(data: &str) -> Result<FlashCommandBatch, String> {
    let separator = data
        .as_bytes()
        .get(64)
        .copied()
        .ok_or_else(|| "Command payload is shorter than the legacy hash prefix".to_owned())?;
    if separator != b';' {
        return Err("Legacy command payload is missing its hash separator".to_owned());
    }
    let hash = data
        .get(..64)
        .ok_or_else(|| "Legacy hash prefix is not valid UTF-8".to_owned())?;
    if !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Legacy hash prefix is not hexadecimal".to_owned());
    }
    let body = data
        .get(65..)
        .ok_or_else(|| "Legacy command payload is empty".to_owned())?;
    serde_json::from_str(body).map_err(|error| format!("Invalid command JSON: {error}"))
}

pub fn player_snapshot(save: &LegacySave, timestamp: i64) -> Result<PlayerSnapshot, String> {
    let root = save.as_value();
    let player_info = root
        .get("playerInfo")
        .cloned()
        .ok_or_else(|| "Save is missing playerInfo".to_owned())?;
    let private_state = root
        .get("privateState")
        .cloned()
        .ok_or_else(|| "Save is missing privateState".to_owned())?;
    let maps = root
        .get("maps")
        .and_then(Value::as_array)
        .ok_or_else(|| "Save is missing maps".to_owned())?;
    let default_map = player_info
        .get("default_map")
        .and_then(as_usize)
        .unwrap_or(0);
    let map = maps
        .get(default_map)
        .cloned()
        .ok_or_else(|| "Default player map does not exist".to_owned())?;

    Ok(PlayerSnapshot {
        result: "ok",
        processed_errors: 0,
        timestamp,
        player_info,
        map,
        private_state,
        // Offline mode never presents real players or remote social accounts.
        neighbors: Vec::new(),
    })
}

pub fn success_response() -> Value {
    json!({"result": "success"})
}

pub fn empty_success_response() -> Value {
    json!({})
}

fn as_usize(value: &Value) -> Option<usize> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .or_else(|| value.as_str().and_then(|text| text.parse::<usize>().ok()))
}
