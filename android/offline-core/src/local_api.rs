//! In-process offline API compatible with the legacy Social Wars Flash client.
//!
//! The API router is transport-agnostic. The Android host can call it directly through
//! a native bridge, or a loopback-only transport can be layered on top if the selected
//! Ruffle integration requires HTTP URLs. It never makes outbound network requests.

use crate::assets::AssetRequest;
use crate::offline_game::OfflineGame;
use crate::protocol::{
    empty_success_response, parse_flash_command_payload, CommandBatchResult,
    DynamicEndpoint,
};
use crate::{LegacySave, SaveStore};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl ApiResponse {
    fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec()),
        }
    }

    fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
        }
    }

    fn text(status: u16, message: &str) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: message.as_bytes().to_vec(),
        }
    }
}

pub struct OfflineApi {
    game: Mutex<OfflineGame>,
    save_store: SaveStore,
    game_assets_root: PathBuf,
    template_assets_root: PathBuf,
    static_villages: HashMap<String, LegacySave>,
    local_neighbor_ids: HashSet<String>,
    session_key: String,
}

impl OfflineApi {
    pub fn new(
        game: OfflineGame,
        save_store: SaveStore,
        game_assets_root: impl Into<PathBuf>,
        template_assets_root: impl Into<PathBuf>,
    ) -> Result<Self, String> {
        Ok(Self {
            game: Mutex::new(game),
            save_store,
            game_assets_root: game_assets_root.into(),
            template_assets_root: template_assets_root.into(),
            static_villages: HashMap::new(),
            local_neighbor_ids: HashSet::new(),
            session_key: generate_session_key()?,
        })
    }

    pub fn session_key(&self) -> &str {
        &self.session_key
    }

    /// Register a preserved local quest/NPC map. It is only read from packaged files;
    /// no remote player or social account is consulted.
    pub fn register_static_village(
        &mut self,
        player_id: &str,
        village_json: &str,
    ) -> Result<(), String> {
        let village = LegacySave::from_json(village_json)?;
        if village.player_id() != Some(player_id) {
            return Err("Static village ID does not match its file ID".to_owned());
        }
        self.static_villages.insert(player_id.to_owned(), village);
        Ok(())
    }

    /// Register a packaged computer-controlled neighbour. Quest-only villages
    /// should use `register_static_village` and are not automatically displayed
    /// as neighbours in the empire bar.
    pub fn register_local_neighbor(
        &mut self,
        player_id: &str,
        village_json: &str,
    ) -> Result<(), String> {
        self.register_static_village(player_id, village_json)?;
        if player_id != "100000030" && player_id != "100000031" {
            self.local_neighbor_ids.insert(player_id.to_owned());
        }
        Ok(())
    }

    pub fn dispatch(&self, method: &str, path: &str, body: &[u8], timestamp: i64) -> ApiResponse {
        let method = method.to_ascii_uppercase();

        if path.starts_with("/static/socialwars/")
            || path.starts_with("/assets/")
            || path.starts_with("/img/")
            || path.starts_with("/avatars/")
            || path.starts_with("/css/")
        {
            if method != "GET" && method != "HEAD" {
                return ApiResponse::empty(405);
            }
            return self.serve_asset(path, method == "HEAD");
        }

        let Some(endpoint) = DynamicEndpoint::from_path(path) else {
            return ApiResponse::text(404, "Offline route not found");
        };

        match endpoint {
            DynamicEndpoint::GetGameConfig if method == "GET" => {
                let fields = match parse_request_fields(path, body) {
                    Ok(fields) => fields,
                    Err(error) => return ApiResponse::text(400, &error),
                };
                if !self.authorized(&fields) {
                    return ApiResponse::text(403, "Offline session key is invalid");
                }
                let game = match self.game.lock() {
                    Ok(game) => game,
                    Err(_) => return ApiResponse::text(500, "Game state lock is unavailable"),
                };
                ApiResponse::json(200, &game.catalog().offline_client_config())
            }
            DynamicEndpoint::GetPlayerInfo if method == "POST" => {
                let fields = match parse_request_fields(path, body) {
                    Ok(fields) => fields,
                    Err(error) => return ApiResponse::text(400, &error),
                };
                if !self.authorized(&fields) {
                    return ApiResponse::text(403, "Offline session key is invalid");
                }
                self.player_info(&fields, timestamp)
            }
            DynamicEndpoint::Command if method == "POST" => {
                let fields = match parse_request_fields(path, body) {
                    Ok(fields) => fields,
                    Err(error) => return ApiResponse::text(400, &error),
                };
                if !self.authorized(&fields) {
                    return ApiResponse::text(403, "Offline session key is invalid");
                }
                self.apply_commands(&fields, timestamp)
            }
            DynamicEndpoint::TrackGameStatus | DynamicEndpoint::SyncErrorTrack
                if method == "POST" => {
                    let fields = match parse_request_fields(path, body) {
                        Ok(fields) => fields,
                        Err(error) => return ApiResponse::text(400, &error),
                    };
                    if self.authorized(&fields) { ApiResponse::empty(200) }
                    else { ApiResponse::text(403, "Offline session key is invalid") }
                }
            DynamicEndpoint::AllianceStub if method == "POST" => {
                let fields = match parse_request_fields(path, body) {
                    Ok(fields) => fields,
                    Err(error) => return ApiResponse::text(400, &error),
                };
                if self.authorized(&fields) {
                    ApiResponse::json(200, &empty_success_response())
                } else {
                    ApiResponse::text(403, "Offline session key is invalid")
                }
            }
            // The original Flash client redirects here after a sync warning.
            // In the offline player there is no HTML login page to return to;
            // a successful empty response lets the SWF recover without leaving
            // the packaged game or opening a browser.
            DynamicEndpoint::NullStub if method == "GET" || method == "POST" => {
                ApiResponse::empty(200)
            }
            DynamicEndpoint::Health if method == "GET" => {
                ApiResponse::json(200, &json!({"status":"ok", "mode":"offline"}))
            }
            _ => ApiResponse::empty(405),
        }
    }

    fn authorized(&self, fields: &HashMap<String, String>) -> bool {
        fields
            .get("user_key")
            .is_some_and(|provided| provided == &self.session_key)
    }

    fn serve_asset(&self, path: &str, _head_only: bool) -> ApiResponse {
        let request = match AssetRequest::parse(path) {
            Ok(request) => request,
            Err(error) => return ApiResponse::text(400, &error),
        };
        if request.root == crate::assets::AssetRoot::Game {
            let relative = request.relative_path.to_string_lossy();
            if !crate::catalog::GameCatalog::is_supported_asset_path(relative.as_ref()) {
                return ApiResponse::empty(404);
            }
        }
        let resolved = match request.resolve_existing(
            &self.game_assets_root,
            &self.template_assets_root,
        ) {
            Ok(path) => path,
            Err(_) => return ApiResponse::empty(404),
        };
        let bytes = match fs::read(resolved) {
            Ok(bytes) => bytes,
            Err(_) => return ApiResponse::empty(404),
        };
        ApiResponse {
            status: 200,
            content_type: request.content_type,
            body: bytes,
        }
    }

    fn player_info(&self, fields: &HashMap<String, String>, timestamp: i64) -> ApiResponse {
        let requested_player = fields.get("user").map(String::as_str).unwrap_or_default();
        let requested_profile = fields.get("USERID").map(String::as_str).unwrap_or_default();
        let map_index = fields
            .get("map")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);

        if requested_player.is_empty() {
            let mut game = match self.game.lock() {
                Ok(game) => game,
                Err(_) => return ApiResponse::text(500, "Game state lock is unavailable"),
            };
            if !requested_profile.is_empty()
                && game.save().player_id() != Some(requested_profile)
            {
                return ApiResponse::json(403, &json!({
                    "result": "error",
                    "processed_errors": 0,
                    "message": "Local profile ID does not match the active save"
                }));
            }
            return match game.prepare_player_snapshot(timestamp) {
                Ok(mut snapshot) => {
                    if let Err(error) = self.save_store.persist(game.save()) {
                        return ApiResponse::text(500, &format!("Could not persist local progress: {error}"));
                    }
                    snapshot.player_info = local_player_info(&snapshot.player_info);
                    snapshot.neighbors = self.local_neighbors();
                    ApiResponse::json(
                        200,
                        &serde_json::to_value(snapshot).unwrap_or_else(|_| json!({"result":"error"})),
                    )
                }
                Err(error) => ApiResponse::text(500, &error),
            };
        }

        if !requested_profile.is_empty() && requested_player == requested_profile {
            let game = match self.game.lock() {
                Ok(game) => game,
                Err(_) => return ApiResponse::text(500, "Game state lock is unavailable"),
            };
            let root = game.save().as_value();
            // Keep every own-profile response offline-safe, including the legacy
            // user=USERID lookup path used by some Flash screens. The default
            // player-info path and NPC path already strip hosted avatar URLs.
            let player_info = root
                .get("playerInfo")
                .map(local_player_info)
                .unwrap_or(Value::Null);
            let private_state = root.get("privateState").cloned().unwrap_or(Value::Null);
            let map = root
                .get("maps")
                .and_then(Value::as_array)
                .and_then(|maps| maps.get(map_index))
                .cloned();
            let Some(map) = map else {
                return ApiResponse::text(404, "Local player map index was not found");
            };
            return ApiResponse::json(200, &json!({
                "result": "ok",
                "processed_errors": 0,
                "timestamp": timestamp,
                "playerInfo": player_info,
                "map": map,
                "privateState": private_state
            }));
        }

        let Some(save) = self.static_villages.get(requested_player) else {
            return ApiResponse::json(404, &json!({
                "result": "error",
                "processed_errors": 0,
                "message": "This local quest map was not found"
            }));
        };

        let root = save.as_value();
        let player_info = match root.get("playerInfo") {
            Some(value) => local_player_info(value),
            None => return ApiResponse::text(500, "Static village is missing playerInfo"),
        };
        let private_state = match root.get("privateState") {
            Some(value) => value.clone(),
            None => return ApiResponse::text(500, "Static village is missing privateState"),
        };
        let map = match root
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
        {
            Some(value) => value.clone(),
            None => return ApiResponse::text(404, "Local quest map index was not found"),
        };

        ApiResponse::json(200, &json!({
            "result": "ok",
            "processed_errors": 0,
            "timestamp": timestamp,
            "playerInfo": player_info,
            "map": map,
            "privateState": private_state
        }))
    }

    /// Return packaged NPC/quest villages as local computer-controlled neighbours.
    /// No remote accounts or saved player profiles are exposed as social contacts.
    fn local_neighbors(&self) -> Vec<Value> {
        let mut neighbors = self
            .local_neighbor_ids
            .iter()
            .filter_map(|player_id| self.static_villages.get(player_id))
            .filter_map(|save| {
                let root = save.as_value();
                let player = root.get("playerInfo")?;
                let default_map = player
                    .get("default_map")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let map = root.get("maps")?.as_array()?.get(default_map)?;
                let mut neighbor = local_player_info(player);
                let object = neighbor.as_object_mut()?;
                for key in ["xp", "level", "gold", "wood", "oil", "steel"] {
                    if let Some(value) = map.get(key) {
                        object.insert(key.to_owned(), value.clone());
                    }
                }
                Some(neighbor)
            })
            .collect::<Vec<_>>();
        neighbors.sort_by(|left, right| {
            left.get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .cmp(right.get("name").and_then(Value::as_str).unwrap_or_default())
        });
        neighbors
    }

    fn apply_commands(&self, fields: &HashMap<String, String>, timestamp: i64) -> ApiResponse {
        let Some(data) = fields.get("data") else {
            return ApiResponse::text(400, "Command request is missing data");
        };
        let requested_profile = fields.get("USERID").map(String::as_str).unwrap_or_default();
        let batch = match parse_flash_command_payload(data) {
            Ok(batch) => batch,
            Err(error) => return ApiResponse::text(400, &error),
        };

        let mut game = match self.game.lock() {
            Ok(game) => game,
            Err(_) => return ApiResponse::text(500, "Game state lock is unavailable"),
        };
        if !requested_profile.is_empty() && game.save().player_id() != Some(requested_profile) {
            return ApiResponse::json(403, &json!({"result":"error", "message":"Local profile mismatch"}));
        }
        let result: CommandBatchResult = game.apply_command_batch(&batch, timestamp);
        if let Err(error) = self.save_store.persist(game.save()) {
            return ApiResponse::text(500, &format!("Could not persist local progress: {error}"));
        }

        ApiResponse::json(200, &json!({
            "result": "success",
            "processed": result.processed,
            "applied": result.applied,
            "unsupported": result.unsupported,
            "errors": result.errors
        }))
    }
}

fn local_player_info(player: &Value) -> Value {
    let mut local = player.clone();
    if let Some(object) = local.as_object_mut() {
        // Preserved profiles sometimes contain hosted avatar URLs. The offline
        // build must not cause the SWF to fetch external images or profile data.
        for key in ["pic", "pic_square", "picture", "avatar", "profile_url"] {
            if object.contains_key(key) {
                object.insert(key.to_owned(), Value::String(String::new()));
            }
        }
    }
    local
}

fn parse_request_fields(path: &str, body: &[u8]) -> Result<HashMap<String, String>, String> {
    let mut fields = HashMap::new();
    if let Some((_, query)) = path.split_once('?') {
        fields.extend(parse_form(query.as_bytes())?);
    }
    if !body.is_empty() {
        fields.extend(parse_form(body)?);
    }
    Ok(fields)
}

fn generate_session_key() -> Result<String, String> {
    // The key gates every state-changing local API endpoint. Never silently
    // downgrade to a timestamp/PID-derived value if the OS CSPRNG is unavailable.
    let mut bytes = [0u8; 24];
    fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|error| format!("Could not obtain a secure offline session key: {error}"))?;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    Ok(output)
}

fn parse_form(body: &[u8]) -> Result<HashMap<String, String>, String> {
    let text = std::str::from_utf8(body).map_err(|_| "Form body is not valid UTF-8".to_owned())?;
    let mut fields = HashMap::new();
    for pair in text.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        fields.insert(percent_decode(key)?, percent_decode(value)?);
    }
    Ok(fields)
}

fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err("Malformed percent-escape in form body".to_owned());
                }
                let high = hex_value(bytes[index + 1])?;
                let low = hex_value(bytes[index + 2])?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| "Decoded form value is not valid UTF-8".to_owned())
}

fn hex_value(value: u8) -> Result<u8, String> {
    match value {
        b'0'..=b'9' => Ok(value - b'0'),
        b'a'..=b'f' => Ok(value - b'a' + 10),
        b'A'..=b'F' => Ok(value - b'A' + 10),
        _ => Err("Malformed percent-escape in form body".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::local_player_info;
    use serde_json::json;

    #[test]
    fn local_player_info_removes_hosted_profile_urls_on_every_lookup_path() {
        let player = json!({
            "name": "Offline Empire",
            "pic": "https://example.invalid/pic.jpg",
            "pic_square": "https://example.invalid/square.jpg",
            "picture": "https://example.invalid/picture.jpg",
            "avatar": "https://example.invalid/avatar.png",
            "profile_url": "https://example.invalid/profile",
            "level": 12
        });

        let sanitized = local_player_info(&player);
        assert_eq!(sanitized["name"], "Offline Empire");
        assert_eq!(sanitized["level"], 12);
        for field in ["pic", "pic_square", "picture", "avatar", "profile_url"] {
            assert_eq!(sanitized[field], "");
        }
    }
}
