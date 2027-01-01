//! Compatibility layer for the JSON save format used by the Social Warriors
//! preservation project. This crate intentionally keeps the legacy document
//! flexible: unknown fields are retained so future ports do not destroy save data.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub mod assets;
pub mod catalog;
pub mod local_api;
pub mod local_server;
pub mod offline_game;
pub mod package;
pub mod protocol;
pub mod session;
pub mod storage;

pub use catalog::GameCatalog;
pub use offline_game::OfflineGame;
pub use package::GamePackage;
pub use session::OfflineSession;
pub use storage::{SaveStore, SaveSummary};
pub use local_server::LoopbackServer;

pub const LEGACY_SAVE_VERSION: &str = "0.01a";
pub const CURRENT_SAVE_VERSION: &str = "0.02a";

pub const LEGACY_PLAYER_UNDECIDED: i64 = 0;
pub const LEGACY_PLAYER_SELF: i64 = 1;
pub const LEGACY_PLAYER_ENEMY: i64 = 2;
pub const LEGACY_PLAYER_NEUTRAL: i64 = 3;
pub const LEGACY_EXPANSION_GRID_WIDTH: i64 = 10;
pub const LEGACY_EXPANSION_CELL_SIZE: i64 = 10;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct ResourceDelta {
    pub xp: i64,
    pub gold: i64,
    pub wood: i64,
    pub oil: i64,
    pub steel: i64,
    pub cash: i64,
    pub mana: i64,
}

#[derive(Clone, Debug)]
pub struct LegacyMapItem {
    pub index: u64,
    pub item_id: i64,
    pub x: i64,
    pub y: i64,
    pub timestamp: i64,
    pub orientation: i64,
    pub stored_items: Value,
    pub attributes: Value,
    pub owner: u8,
    /// Fields beyond the documented eight-element tuple are retained verbatim.
    pub extra_fields: Vec<Value>,
    /// The complete original tuple is retained for lossless downstream migration.
    pub raw_tuple: Value,
}

impl LegacyMapItem {
    /// Return a candidate 1-based row-major 10x10 cell derived from observed coordinates.
    ///
    /// This mapping is metadata only, not an authoritative client placement/unlock rule.
    /// Coordinates outside the observed 0..99 range return None rather than being clamped.
    pub fn candidate_expansion_tile_id(&self) -> Option<u16> {
        if self.x < 0 || self.y < 0
            || self.x >= LEGACY_EXPANSION_GRID_WIDTH * LEGACY_EXPANSION_CELL_SIZE
            || self.y >= LEGACY_EXPANSION_GRID_WIDTH * LEGACY_EXPANSION_CELL_SIZE
        {
            return None;
        }
        Some(((self.y / LEGACY_EXPANSION_CELL_SIZE) * LEGACY_EXPANSION_GRID_WIDTH
            + (self.x / LEGACY_EXPANSION_CELL_SIZE) + 1) as u16)
    }
}

#[derive(Clone, Debug)]
pub struct LegacyMapSnapshot {
    pub map_index: usize,
    /// The entire original map object except its separately typed items dictionary.
    pub metadata: Value,
    /// None means the source map omitted the field; Some(empty) is an explicit empty list.
    pub expansion_ids: Option<Vec<u16>>,
    /// None means the map omitted its items dictionary; Some(empty) is an explicit empty map.
    pub items: Option<Vec<LegacyMapItem>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyResourceSnapshot {
    pub map_index: usize,
    pub xp: i64,
    pub gold: i64,
    pub wood: i64,
    pub oil: i64,
    pub steel: i64,
    pub cash: i64,
    pub mana: i64,
}

#[derive(Clone, Debug)]
pub struct LegacyProfileSnapshot {
    /// Unknown root-level fields retained without interpretation.
    pub root_metadata: Value,
    pub player_info: Value,
    pub private_state: Value,
    pub maps: Vec<LegacyMapSnapshot>,
}

#[derive(Clone, Debug)]
pub struct LegacySave {
    document: Value,
}

impl LegacySave {
    /// Parse, validate, and migrate a legacy save document.
    pub fn from_json(input: &str) -> Result<Self, String> {
        let document: Value =
            serde_json::from_str(input).map_err(|error| format!("Invalid save JSON: {error}"))?;
        let mut save = Self { document };
        save.validate()?;
        save.migrate()?;
        Ok(save)
    }

    /// Create a new local save from the repository's initial village template.
    pub fn from_initial_template(
        input: &str,
        player_id: &str,
        timestamp: i64,
    ) -> Result<Self, String> {
        if player_id.trim().is_empty() {
            return Err("Player ID cannot be empty".to_owned());
        }

        let document: Value =
            serde_json::from_str(input).map_err(|error| format!("Invalid initial village JSON: {error}"))?;
        let mut save = Self { document };

        save.document
            .get_mut("playerInfo")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Initial village is missing playerInfo".to_owned())?
            .insert("pid".to_owned(), Value::String(player_id.to_owned()));

        let first_map = save
            .document
            .get_mut("maps")
            .and_then(Value::as_array_mut)
            .and_then(|maps| maps.first_mut())
            .ok_or_else(|| "Initial village does not contain a map".to_owned())?;
        first_map
            .as_object_mut()
            .ok_or_else(|| "Initial map is not an object".to_owned())?
            .insert("timestamp".to_owned(), json!(timestamp));

        save.document
            .get_mut("privateState")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Initial village is missing privateState".to_owned())?
            .insert("timeStampDartsReset".to_owned(), json!(0));

        save.document["version"] = Value::Null;
        save.validate()?;
        save.migrate()?;
        Ok(save)
    }

    /// Validate the structural fields that the original local server requires.
    pub fn validate(&self) -> Result<(), String> {
        let root = self
            .document
            .as_object()
            .ok_or_else(|| "Save root must be a JSON object".to_owned())?;

        if root.get("playerInfo").and_then(Value::as_object).is_none() {
            return Err("Save is missing playerInfo".to_owned());
        }
        if root.get("privateState").and_then(Value::as_object).is_none() {
            return Err("Save is missing privateState".to_owned());
        }

        let maps = root
            .get("maps")
            .and_then(Value::as_array)
            .filter(|maps| !maps.is_empty())
            .ok_or_else(|| "Save must contain at least one map".to_owned())?;

        for (index, map) in maps.iter().enumerate() {
            let object = map
                .as_object()
                .ok_or_else(|| format!("Map {index} must be an object"))?;

            if object.get("items").and_then(Value::as_object).is_none() {
                return Err(format!("Map {index} is missing its items object"));
            }
            if !object.contains_key("oil") || !object.contains_key("steel") {
                return Err(format!("Map {index} is not a supported Social Wars map"));
            }
            if object.contains_key("stone") || object.contains_key("food") {
                return Err(format!("Map {index} appears to belong to a different game"));
            }
        }

        Ok(())
    }

    /// Apply the same save-version migration used by the preserved desktop server.
    /// Unknown keys and values are left untouched.
    pub fn migrate(&mut self) -> Result<bool, String> {
        let root = self
            .document
            .as_object_mut()
            .ok_or_else(|| "Save root must be a JSON object".to_owned())?;

        if !root.contains_key("version") || root.get("version").is_some_and(Value::is_null) {
            root.insert(
                "version".to_owned(),
                Value::String(LEGACY_SAVE_VERSION.to_owned()),
            );
        }

        let version = root
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        if version != LEGACY_SAVE_VERSION {
            return Ok(false);
        }

        let private_state = root
            .get_mut("privateState")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Save is missing privateState".to_owned())?;

        for key in ["inventoryItems", "deadHeroes", "magics"] {
            if !private_state.get(key).is_some_and(Value::is_object) {
                private_state.insert(key.to_owned(), Value::Object(Map::new()));
            }
        }

        let maps = root
            .get_mut("maps")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "Save is missing maps".to_owned())?;

        for (index, map) in maps.iter_mut().enumerate() {
            let object = map
                .as_object_mut()
                .ok_or_else(|| format!("Map {index} must be an object"))?;
            if !object.get("questTimes").is_some_and(Value::is_object) {
                object.insert("questTimes".to_owned(), Value::Object(Map::new()));
            }
        }

        root.insert(
            "version".to_owned(),
            Value::String(CURRENT_SAVE_VERSION.to_owned()),
        );
        Ok(true)
    }

    pub fn player_id(&self) -> Option<&str> {
        self.document
            .get("playerInfo")?
            .get("pid")?
            .as_str()
    }

    pub fn player_name(&self) -> Option<&str> {
        self.document
            .get("playerInfo")?
            .get("name")?
            .as_str()
    }

    pub fn map_count(&self) -> usize {
        self.document
            .get("maps")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }

    /// Read all seven preserved balance fields without mixing map, player and private-state
    /// storage locations (cash and mana are intentionally not conflated).
    pub fn resource_snapshot(&self, map_index: usize) -> Result<LegacyResourceSnapshot, String> {
        Ok(LegacyResourceSnapshot {
            map_index,
            xp: self.resource(map_index, "xp")?,
            gold: self.resource(map_index, "gold")?,
            wood: self.resource(map_index, "wood")?,
            oil: self.resource(map_index, "oil")?,
            steel: self.resource(map_index, "steel")?,
            cash: self.resource(map_index, "cash")?,
            mana: self.resource(map_index, "mana")?,
        })
    }

    /// Return every preserved profile section together, without interpreting player/private
    /// state fields that have not yet been mapped to native gameplay systems.
    pub fn profile_snapshot(&self) -> Result<LegacyProfileSnapshot, String> {
        let root = self.document.as_object()
            .ok_or_else(|| "Save root must be an object".to_owned())?;
        let player_info = root.get("playerInfo")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or_else(|| "Save is missing playerInfo".to_owned())?;
        let private_state = root.get("privateState")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or_else(|| "Save is missing privateState".to_owned())?;
        let maps_value = root.get("maps")
            .and_then(Value::as_array)
            .ok_or_else(|| "Save is missing maps".to_owned())?;
        let maps = (0..maps_value.len())
            .map(|index| self.map_snapshot(index))
            .collect::<Result<Vec<_>, _>>()?;
        let mut root_metadata = Value::Object(root.clone());
        if let Some(object) = root_metadata.as_object_mut() {
            object.remove("playerInfo");
            object.remove("privateState");
            object.remove("maps");
        }
        Ok(LegacyProfileSnapshot {
            root_metadata,
            player_info,
            private_state,
            maps,
        })
    }

    /// Read the unique source expansion IDs for a map, preserving the distinction between
    /// an explicitly empty list and a missing/malformed expansion field.
    pub fn map_expansion_ids(&self, map_index: usize) -> Result<Vec<u16>, String> {
        let map = self.document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .ok_or_else(|| format!("Map {map_index} was not found"))?;
        let values = map.get("expansions")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("Map {map_index} expansions must be an array"))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut result = Vec::with_capacity(values.len());
        for value in values {
            let id = value.as_u64()
                .filter(|id| *id > 0 && *id <= u16::MAX as u64)
                .ok_or_else(|| format!("Map {map_index} contains an invalid expansion ID"))?;
            if !seen.insert(id) {
                return Err(format!("Map {map_index} contains duplicate expansion ID {id}"));
            }
            result.push(id as u16);
        }
        result.sort_unstable();
        Ok(result)
    }

    /// Return one lossless map-level snapshot, combining metadata, expansion IDs and
    /// deterministically sorted typed items without narrowing or rewriting unknown fields.
    pub fn map_snapshot(&self, map_index: usize) -> Result<LegacyMapSnapshot, String> {
        let map = self.document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .and_then(Value::as_object)
            .ok_or_else(|| format!("Map {map_index} must be an object"))?;
        let mut metadata = Value::Object(map.clone());
        metadata.as_object_mut().unwrap().remove("items");
        let expansion_ids = if map.contains_key("expansions") {
            Some(self.map_expansion_ids(map_index)?)
        } else {
            None
        };
        let items = if map.contains_key("items") {
            Some(self.map_items(map_index)?)
        } else {
            None
        };
        Ok(LegacyMapSnapshot { map_index, metadata, expansion_ids, items })
    }

    /// Return the original eight-field item tuples as a validated, numerically sorted view.
    /// The complete raw tuple, store list, attributes and future trailing fields are retained.
    pub fn map_items(&self, map_index: usize) -> Result<Vec<LegacyMapItem>, String> {
        let map = self.document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .ok_or_else(|| format!("Map {map_index} was not found"))?;
        let items = map.get("items")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("Map {map_index} items must be an object"))?;
        let mut parsed = Vec::with_capacity(items.len());
        let mut seen_indices = std::collections::BTreeSet::new();

        for (key, raw_tuple) in items {
            let index = key.parse::<u64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| format!("Map item key {key:?} is not a positive integer"))?;
            if !seen_indices.insert(index) {
                return Err(format!("Map {map_index} contains duplicate numeric item index {index}"));
            }

            let tuple = raw_tuple.as_array()
                .ok_or_else(|| format!("Map item {index} must be an array"))?;
            if tuple.len() < 8 {
                return Err(format!("Map item {index} tuple has fewer than eight fields"));
            }
            let integer = |field: usize, name: &str| -> Result<i64, String> {
                tuple[field].as_i64()
                    .ok_or_else(|| format!("Map item {index} {name} must be an integer"))
            };
            let item_id = integer(0, "item ID")?;
            let x = integer(1, "x coordinate")?;
            let y = integer(2, "y coordinate")?;
            let timestamp = integer(3, "timestamp")?;
            let orientation = integer(4, "orientation")?;
            let owner = integer(7, "owner")?;
            if item_id <= 0 {
                return Err(format!("Map item {index} has a non-positive item ID"));
            }
            if x < 0 || y < 0 {
                return Err(format!("Map item {index} has a negative coordinate"));
            }
            if !(0..=3).contains(&orientation) {
                return Err(format!("Map item {index} has an unsupported orientation {orientation}"));
            }
            if !(LEGACY_PLAYER_UNDECIDED..=LEGACY_PLAYER_NEUTRAL).contains(&owner) {
                return Err(format!("Map item {index} has an unknown owner ID {owner}"));
            }
            if !tuple[5].is_array() {
                return Err(format!("Map item {index} stored-items field must be an array"));
            }
            if !tuple[6].is_object() {
                return Err(format!("Map item {index} attributes field must be an object"));
            }

            parsed.push(LegacyMapItem {
                index,
                item_id,
                x,
                y,
                timestamp,
                orientation,
                stored_items: tuple[5].clone(),
                attributes: tuple[6].clone(),
                owner: owner as u8,
                extra_fields: tuple.iter().skip(8).cloned().collect(),
                raw_tuple: raw_tuple.clone(),
            });
        }
        parsed.sort_by_key(|item| item.index);
        Ok(parsed)
    }

    pub fn resource(&self, map_index: usize, name: &str) -> Result<i64, String> {
        let value = match name {
            "cash" => self.document.get("playerInfo").and_then(|v| v.get("cash")),
            "mana" => self.document.get("privateState").and_then(|v| v.get("mana")),
            "xp" | "gold" | "wood" | "oil" | "steel" => {
                self.document
                    .get("maps")
                    .and_then(Value::as_array)
                    .and_then(|maps| maps.get(map_index))
                    .and_then(|map| map.get(name))
            }
            _ => return Err(format!("Unsupported resource: {name}")),
        };

        value
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("Resource {name} is missing or is not an integer"))
    }

    /// Apply resource changes using the legacy game's non-negative balance rule.
    pub fn apply_resource_delta(
        &mut self,
        map_index: usize,
        delta: ResourceDelta,
    ) -> Result<(), String> {
        // Stage every balance change so a missing field or arithmetic overflow cannot
        // leave map resources updated while player/private balances remain unchanged.
        let mut staged = self.document.clone();
        let map = staged
            .get_mut("maps")
            .and_then(Value::as_array_mut)
            .and_then(|maps| maps.get_mut(map_index))
            .ok_or_else(|| format!("Map {map_index} was not found"))?;
        add_non_negative(map, "xp", delta.xp)?;
        add_non_negative(map, "gold", delta.gold)?;
        add_non_negative(map, "wood", delta.wood)?;
        add_non_negative(map, "oil", delta.oil)?;
        add_non_negative(map, "steel", delta.steel)?;

        let player_info = staged
            .get_mut("playerInfo")
            .ok_or_else(|| "Save is missing playerInfo".to_owned())?;
        add_non_negative(player_info, "cash", delta.cash)?;

        let private_state = staged
            .get_mut("privateState")
            .ok_or_else(|| "Save is missing privateState".to_owned())?;
        add_non_negative(private_state, "mana", delta.mana)?;

        self.document = staged;
        Ok(())
    }

    /// Add an item to the map using the eight-element legacy item tuple.
    ///
    /// This low-level helper creates a neutral tuple. The game command adapter uses
    /// `place_item_with_attributes` to initialise item-specific construction flags.
    pub fn place_item(
        &mut self,
        map_index: usize,
        item_index: u64,
        item_id: i64,
        x: i64,
        y: i64,
        timestamp: i64,
        orientation: i64,
        owner: i64,
    ) -> Result<(), String> {
        self.place_item_with_attributes(
            map_index,
            item_index,
            item_id,
            x,
            y,
            timestamp,
            orientation,
            owner,
            Value::Object(Map::new()),
        )
    }

    pub fn place_item_with_attributes(
        &mut self,
        map_index: usize,
        item_index: u64,
        item_id: i64,
        x: i64,
        y: i64,
        timestamp: i64,
        orientation: i64,
        owner: i64,
        attributes: Value,
    ) -> Result<(), String> {
        if !attributes.is_object() {
            return Err("Map item attributes must be a JSON object".to_owned());
        }
        let map = self.map_mut(map_index)?;
        let items = map
            .get_mut("items")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Map items must be an object".to_owned())?;
        let key = item_index.to_string();

        if items.contains_key(&key) {
            return Err(format!("Map item index {item_index} already exists"));
        }

        items.insert(
            key,
            json!([item_id, x, y, timestamp, orientation, [], attributes, owner]),
        );
        Ok(())
    }

    pub fn move_item(
        &mut self,
        map_index: usize,
        item_index: u64,
        x: i64,
        y: i64,
    ) -> Result<(), String> {
        let item = self.item_mut(map_index, item_index)?;
        let tuple = item
            .as_array_mut()
            .ok_or_else(|| "Map item must be an array".to_owned())?;
        if tuple.len() < 8 {
            return Err("Map item tuple is incomplete".to_owned());
        }
        tuple[1] = json!(x);
        tuple[2] = json!(y);
        Ok(())
    }

    pub fn rotate_item(
        &mut self,
        map_index: usize,
        item_index: u64,
        orientation: i64,
    ) -> Result<(), String> {
        let item = self.item_mut(map_index, item_index)?;
        let tuple = item
            .as_array_mut()
            .ok_or_else(|| "Map item must be an array".to_owned())?;
        if tuple.len() < 8 {
            return Err("Map item tuple is incomplete".to_owned());
        }
        tuple[4] = json!(orientation);
        Ok(())
    }

    pub fn remove_item(&mut self, map_index: usize, item_index: u64) -> Result<Value, String> {
        let map = self.map_mut(map_index)?;
        map.get_mut("items")
            .and_then(Value::as_object_mut)
            .and_then(|items| items.remove(&item_index.to_string()))
            .ok_or_else(|| format!("Map item {item_index} was not found"))
    }

    /// Move an item from the map into the legacy store inventory.
    pub fn store_item(&mut self, map_index: usize, item_index: u64) -> Result<i64, String> {
        // Validate the entry and destination store before removing anything.
        let item_id = self
            .document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .and_then(|map| map.get("items"))
            .and_then(|items| items.get(item_index.to_string()))
            .and_then(Value::as_array)
            .and_then(|tuple| tuple.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| "Stored map item has an invalid item ID".to_owned())?;

        let store_exists = self
            .document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .and_then(|map| map.get("store"))
            .and_then(Value::as_object)
            .is_some();
        if !store_exists {
            return Err("Map store must be an object".to_owned());
        }

        self.remove_item(map_index, item_index)?;
        let map = self.map_mut(map_index)?;
        let store = map
            .get_mut("store")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Map store must be an object".to_owned())?;
        let key = item_id.to_string();
        let count = store.get(&key).and_then(Value::as_i64).unwrap_or(0);
        store.insert(key, json!(count.saturating_add(1)));
        Ok(item_id)
    }

    /// Restore a stored item at a new map position.
    pub fn place_stored_item(
        &mut self,
        map_index: usize,
        item_index: u64,
        item_id: i64,
        x: i64,
        y: i64,
        timestamp: i64,
        orientation: i64,
        owner: i64,
    ) -> Result<(), String> {
        let key = item_id.to_string();
        let count = self
            .document
            .get("maps")
            .and_then(Value::as_array)
            .and_then(|maps| maps.get(map_index))
            .and_then(|map| map.get("store"))
            .and_then(|store| store.get(&key))
            .and_then(Value::as_i64)
            .unwrap_or(0);

        if count <= 0 {
            return Err(format!("Item {item_id} is not available in the store"));
        }

        self.place_item(
            map_index,
            item_index,
            item_id,
            x,
            y,
            timestamp,
            orientation,
            owner,
        )?;

        let map = self.map_mut(map_index)?;
        let store = map
            .get_mut("store")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "Map store must be an object".to_owned())?;

        if count <= 1 {
            store.remove(&key);
        } else {
            store.insert(key, json!(count - 1));
        }
        Ok(())
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.document)
            .map_err(|error| format!("Could not serialize save: {error}"))
    }

    /// Write to a temporary sibling and rename it so an interrupted write does
    /// not leave a partially written player save.
    pub fn write_atomic(&self, destination: impl AsRef<Path>) -> Result<(), String> {
        let destination = destination.as_ref();
        if let Some(parent) = destination.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create save directory: {error}"))?;
            }
        }

        let temporary = temporary_path(destination);
        let encoded = self.to_json_pretty()?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| format!("Could not create temporary save: {error}"))?;
        if let Err(error) = file.write_all(encoded.as_bytes()).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Could not write temporary save: {error}"));
        }
        drop(file);
        if let Err(error) = fs::rename(&temporary, destination) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Could not finalize save file: {error}"));
        }
        if let Some(parent) = destination.parent().filter(|path| !path.as_os_str().is_empty()) {
            if let Ok(directory) = File::open(parent) {
                let _ = directory.sync_all();
            }
        }
        Ok(())
    }

    pub fn as_value(&self) -> &Value {
        &self.document
    }

    pub fn as_value_mut(&mut self) -> &mut Value {
        &mut self.document
    }

    fn map_mut(&mut self, map_index: usize) -> Result<&mut Value, String> {
        self.document
            .get_mut("maps")
            .and_then(Value::as_array_mut)
            .and_then(|maps| maps.get_mut(map_index))
            .ok_or_else(|| format!("Map {map_index} was not found"))
    }

    fn item_mut(&mut self, map_index: usize, item_index: u64) -> Result<&mut Value, String> {
        self.map_mut(map_index)?
            .get_mut("items")
            .and_then(Value::as_object_mut)
            .and_then(|items| items.get_mut(&item_index.to_string()))
            .ok_or_else(|| format!("Map item {item_index} was not found"))
    }
}

fn add_non_negative(container: &mut Value, key: &str, delta: i64) -> Result<(), String> {
    let object = container
        .as_object_mut()
        .ok_or_else(|| format!("Container for {key} must be an object"))?;
    let current = object
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("Resource {key} is missing or is not an integer"))?;
    let updated = current.checked_add(delta)
        .ok_or_else(|| format!("Resource {key} balance overflow"))?;
    object.insert(key.to_owned(), json!(updated.max(0)));
    Ok(())
}

#[cfg(test)]
mod legacy_map_item_tests {
    use super::*;

    #[test]
    fn reads_real_initial_village_items_and_preserves_source_owners() {
        let save = LegacySave::from_initial_template(
            include_str!("../../../villages/initial.json"),
            "legacy-map-test",
            1_700_000_000,
        ).unwrap();
        let items = save.map_items(0).unwrap();

        assert_eq!(items.len(), 40);
        assert_eq!(items.first().unwrap().index, 1);
        assert_eq!(items.first().unwrap().item_id, 26);
        assert_eq!(items.first().unwrap().owner, 1);
        assert_eq!(items.iter().filter(|item| item.owner == 1).count(), 20);
        assert_eq!(items.iter().filter(|item| item.owner == 3).count(), 20);
        assert_eq!(items.iter().map(|item| item.x).max(), Some(99));
        assert_eq!(items.iter().map(|item| item.y).max(), Some(92));
        assert!(items.iter().all(|item| item.raw_tuple.as_array().unwrap().len() == 8));
        let expansions = save.map_expansion_ids(0).unwrap();
        assert_eq!(expansions, vec![35, 36, 45, 46]);
        assert!(items.iter().filter(|item| item.owner == LEGACY_PLAYER_SELF as u8)
            .all(|item| item.candidate_expansion_tile_id().is_some_and(|tile| expansions.contains(&tile))));
    }

    #[test]
    fn resource_delta_updates_all_balance_scopes_and_clamps_at_zero() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test","cash":10},
            "privateState":{"mana":3},
            "maps":[{"xp":8,"gold":6,"wood":7,"oil":4,"steel":5,
                "expansions":[],"items":{}}]
        }"#;
        let mut save = LegacySave::from_json(source).unwrap();
        save.apply_resource_delta(0, ResourceDelta {
            xp: -20, gold: 1, wood: 2, oil: -4, steel: -5,
            cash: -15, mana: 7,
        }).unwrap();
        assert_eq!(save.resource_snapshot(0).unwrap(), LegacyResourceSnapshot {
            map_index: 0, xp: 0, gold: 7, wood: 9, oil: 0, steel: 0,
            cash: 0, mana: 10,
        });
    }

    #[test]
    fn resource_delta_is_atomic_when_a_later_balance_overflows() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test","cash":10},
            "privateState":{"mana":3},
            "maps":[{"xp":8,"gold":6,"wood":7,"oil":4,"steel":5,
                "expansions":[],"items":{}}]
        }"#;
        let mut save = LegacySave::from_json(source).unwrap();
        let before = save.as_value().clone();
        let result = save.apply_resource_delta(0, ResourceDelta {
            xp: 10, gold: 1, wood: 2, oil: 3, steel: 4,
            cash: i64::MAX, mana: 1,
        });
        assert!(result.unwrap_err().contains("overflow"));
        assert_eq!(save.as_value(), &before);
    }

    #[test]
    fn resource_snapshot_keeps_map_player_and_private_balances_separate() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test","cash":321},
            "privateState":{"mana":17},
            "maps":[{"oil":4,"steel":5,"gold":6,"wood":7,"xp":8,
                "expansions":[],"items":{}}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let resources = save.resource_snapshot(0).unwrap();
        assert_eq!(resources, LegacyResourceSnapshot {
            map_index: 0, xp: 8, gold: 6, wood: 7, oil: 4,
            steel: 5, cash: 321, mana: 17,
        });
    }

    #[test]
    fn profile_snapshot_preserves_player_private_root_and_map_state() {
        let source = r#"{
            "version":"0.01a",
            "custom_root_field":{"keep":true},
            "playerInfo":{"pid":"legacy-test","cash":321,"custom_player":"x"},
            "privateState":{"mana":17,"questProgress":{"unknown":9}},
            "maps":[{"oil":4,"steel":5,"gold":6,"wood":7,"xp":8,
                "expansions":[],"items":{"1":[26,1,2,3,0,[],{"life":10},1]},
                "future_map":{"token":"preserved"}}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let snapshot = save.profile_snapshot().unwrap();

        assert_eq!(snapshot.root_metadata["custom_root_field"]["keep"], true);
        assert_eq!(snapshot.player_info["cash"], 321);
        assert_eq!(snapshot.player_info["custom_player"], "x");
        assert_eq!(snapshot.private_state["mana"], 17);
        assert_eq!(snapshot.private_state["questProgress"]["unknown"], 9);
        assert_eq!(snapshot.maps.len(), 1);
        assert_eq!(snapshot.maps[0].metadata["future_map"]["token"], "preserved");
        assert_eq!(snapshot.maps[0].items.as_ref().unwrap()[0].owner,
                   LEGACY_PLAYER_SELF as u8);
    }

    #[test]
    fn profile_snapshot_preserves_maps_that_omit_optional_collections() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[
                {"id":1,"level":1,"items":{},"expansions":[]},
                {"id":2,"level":2,"scenario":"without-expansions-or-items"}
            ]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let snapshot = save.profile_snapshot().unwrap();

        assert_eq!(snapshot.maps.len(), 2);
        assert_eq!(snapshot.maps[0].items.as_ref().unwrap().len(), 0);
        assert_eq!(snapshot.maps[0].expansion_ids, Some(Vec::new()));
        assert!(snapshot.maps[1].items.is_none());
        assert_eq!(snapshot.maps[1].expansion_ids, None);
        assert_eq!(snapshot.maps[1].metadata["scenario"], "without-expansions-or-items");
    }

    #[test]
    fn typed_map_reader_preserves_ids_without_catalogue_matches() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"expansions":[],"items":{
                "1":[302,4,5,0,0,[],{"special":"decor"},3],
                "2":[5007,8,9,0,2,[],{"event":true},1]
            }}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let items = save.map_items(0).unwrap();
        assert_eq!(items.iter().map(|item| item.item_id).collect::<Vec<_>>(),
                   vec![302, 5007]);
        assert_eq!(items[0].raw_tuple[6]["special"], "decor");
        assert_eq!(items[1].raw_tuple[6]["event"], true);
        assert_eq!(items[0].owner, LEGACY_PLAYER_NEUTRAL as u8);
        assert_eq!(items[1].owner, LEGACY_PLAYER_SELF as u8);
    }

    #[test]
    fn map_snapshot_preserves_map_fields_and_separates_typed_items() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"id":17,"world_id":4,"level":8,"xp":901,"gold":1234,
                "expansions":[35],"future_map_flag":{"enabled":true},
                "items":{"1":[26,51,41,123,1,[1001],{"life":500},1]}}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let snapshot = save.map_snapshot(0).unwrap();

        assert_eq!(snapshot.map_index, 0);
        assert_eq!(snapshot.metadata["id"], 17);
        assert_eq!(snapshot.metadata["world_id"], 4);
        assert_eq!(snapshot.metadata["level"], 8);
        assert_eq!(snapshot.metadata["gold"], 1234);
        assert_eq!(snapshot.metadata["future_map_flag"]["enabled"], true);
        assert!(snapshot.metadata.get("items").is_none());
        assert_eq!(snapshot.expansion_ids, Some(vec![35]));
        assert_eq!(snapshot.items.as_ref().unwrap().len(), 1);
        assert_eq!(snapshot.items.as_ref().unwrap()[0].owner, LEGACY_PLAYER_SELF as u8);
    }

    #[test]
    fn expansion_id_reader_rejects_duplicates_and_out_of_range_values() {
        let duplicate = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"expansions":[35,35],"items":{}}]
        }"#;
        let save = LegacySave::from_json(duplicate).unwrap();
        assert!(save.map_expansion_ids(0).unwrap_err().contains("duplicate expansion ID"));

        let invalid = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"expansions":[0],"items":{}}]
        }"#;
        let save = LegacySave::from_json(invalid).unwrap();
        assert!(save.map_expansion_ids(0).unwrap_err().contains("invalid expansion ID"));
    }

    #[test]
    fn reads_larger_quest_map_with_original_mixed_owners() {
        let save = LegacySave::from_json(
            include_str!("../../../villages/quest/100000014.json")
        ).unwrap();
        let items = save.map_items(0).unwrap();

        assert_eq!(items.len(), 841);
        assert_eq!(items.iter().filter(|item| item.owner == LEGACY_PLAYER_SELF as u8).count(), 840);
        assert_eq!(items.iter().filter(|item| item.owner == LEGACY_PLAYER_NEUTRAL as u8).count(), 1);
        assert!(items.iter().all(|item| item.raw_tuple.as_array().unwrap().len() == 8));
    }

    #[test]
    fn map_item_view_preserves_store_attributes_and_future_tuple_fields() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"items":{
                "7":[26,51,41,123,1,[1001],{"life":500},3,"future-field",{"extra":true}]
            }}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let items = save.map_items(0).unwrap();
        let item = &items[0];

        assert_eq!(item.item_id, 26);
        assert_eq!(item.owner, 3);
        assert_eq!(item.stored_items, json!([1001]));
        assert_eq!(item.attributes, json!({"life":500}));
        assert_eq!(item.extra_fields, vec![json!("future-field"), json!({"extra":true})]);
        assert_eq!(item.raw_tuple, json!([
            26,51,41,123,1,[1001],{"life":500},3,"future-field",{"extra":true}
        ]));
    }

    #[test]
    fn map_item_reader_sorts_numeric_indices_not_json_key_text() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"items":{
                "10":[26,10,10,0,0,[],{},1],
                "2":[23,2,2,0,0,[],{},3]
            }}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        let items = save.map_items(0).unwrap();
        assert_eq!(items.iter().map(|item| item.index).collect::<Vec<_>>(), vec![2, 10]);
        assert_eq!(items[0].owner, LEGACY_PLAYER_NEUTRAL as u8);
        assert_eq!(items[1].owner, LEGACY_PLAYER_SELF as u8);
    }

    #[test]
    fn map_item_reader_rejects_duplicate_numeric_keys() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"items":{
                "1":[26,10,10,0,0,[],{},1],
                "01":[23,2,2,0,0,[],{},3]
            }}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        assert!(save.map_items(0).unwrap_err().contains("duplicate numeric item index 1"));
    }

    #[test]
    fn typed_map_item_view_rejects_unknown_owner_without_rewriting_save() {
        let source = r#"{
            "playerInfo":{"pid":"legacy-test"},
            "privateState":{},
            "maps":[{"oil":0,"steel":0,"items":{
                "1":[26,10,10,0,0,[],{},4]
            }}]
        }"#;
        let save = LegacySave::from_json(source).unwrap();
        assert!(save.map_items(0).unwrap_err().contains("unknown owner ID 4"));
        assert_eq!(save.as_value()["maps"][0]["items"]["1"][7], 4);
    }
}

fn temporary_path(destination: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let mut name = destination.as_os_str().to_owned();
    name.push(format!(".{}.{}.tmp", std::process::id(), id));
    PathBuf::from(name)
}
