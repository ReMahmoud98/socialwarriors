//! Read-only access to the complete preserved Social Wars item and progression catalogue.
//! Building and unit records stay available to the original Flash client.

use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct GameCatalog {
    document: Value,
    item_indices: HashMap<i64, usize>,
    goal_indices: HashMap<i64, usize>,
}

impl GameCatalog {
    pub fn from_json(input: &str) -> Result<Self, String> {
        let document: Value = serde_json::from_str(input)
            .map_err(|error| format!("Invalid game catalogue JSON: {error}"))?;
        Self::from_document(document)
    }

    /// Load the base catalogue and apply the JSON Patch files listed by the
    /// preservation project's config/patch/patches.txt, in the supplied order.
    pub fn from_json_with_patches(input: &str, patches: &[&str]) -> Result<Self, String> {
        let mut document: Value = serde_json::from_str(input)
            .map_err(|error| format!("Invalid game catalogue JSON: {error}"))?;
        for (index, patch_text) in patches.iter().enumerate() {
            let patch: Value = serde_json::from_str(patch_text)
                .map_err(|error| format!("Invalid catalogue patch {index}: {error}"))?;
            apply_json_patch(&mut document, &patch)
                .map_err(|error| format!("Could not apply catalogue patch {index}: {error}"))?;
        }
        Self::from_document(document)
    }

    fn from_document(mut document: Value) -> Result<Self, String> {
        remove_duplicate_items(&mut document)?;
        let items = document
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| "Game catalogue is missing the items array".to_owned())?;
        let goals = document
            .get("goals")
            .and_then(Value::as_array)
            .ok_or_else(|| "Game catalogue is missing the goals array".to_owned())?;
        let levels = document
            .get("levels")
            .and_then(Value::as_array)
            .ok_or_else(|| "Game catalogue is missing the levels array".to_owned())?;

        let mut item_indices = HashMap::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            if let Some(id) = item.get("id").and_then(as_i64) {
                item_indices.insert(id, index);
            }
        }

        let mut goal_indices = HashMap::with_capacity(goals.len());
        for (index, goal) in goals.iter().enumerate() {
            if let Some(id) = goal.get("id").and_then(as_i64) {
                goal_indices.insert(id, index);
            }
        }

        if item_indices.is_empty() || levels.is_empty() {
            return Err("Game catalogue contains no usable items or levels".to_owned());
        }

        Ok(Self {
            document,
            item_indices,
            goal_indices,
        })
    }

    pub fn raw(&self) -> &Value {
        &self.document
    }

    /// Return the complete patched catalogue expected by the original 1.5.4
    /// Flash client. Offline behaviour is enforced by the local API and the
    /// player-data response, not by deleting unit, magic, or quest definitions.
    /// Filtering these records caused the original client to fail when it tried
    /// to load unit sprites or initialise campaign and research panels.
    pub fn offline_client_config(&self) -> Value {
        self.document.clone()
    }

    /// Check whether a requested asset is part of the preserved game payload.
    /// Item sprite and thumbnail names are derived from the patched catalogue;
    /// all other asset paths must belong to a known static asset folder.
    pub fn is_supported_asset_path(relative_path: &str) -> bool {
        if let Some(file_name) = relative_path.strip_prefix("sprites/") {
            return !file_name.is_empty()
                && !file_name.contains('/')
                && file_name.ends_with(".swf");
        }
        if let Some(file_name) = relative_path.strip_prefix("thumbs/") {
            return !file_name.is_empty()
                && !file_name.contains('/')
                && file_name.ends_with(".jpg");
        }

        matches!(
            relative_path,
            "flash/SWLoader.swf" | "flash/Basesec_1.5.4.swf"
        ) || [
            "images/",
            "sounds/",
            "fonts/",
            "characters_2/",
            "externalized/",
            "fx/",
            "magic/",
            "swf/",
        ]
        .iter()
        .any(|prefix| relative_path.starts_with(prefix))
    }

    pub fn item_count(&self) -> usize {
        self.item_indices.len()
    }

    pub fn goal_count(&self) -> usize {
        self.goal_indices.len()
    }

    pub fn level_count(&self) -> usize {
        self.document
            .get("levels")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }

    pub fn item(&self, item_id: i64) -> Option<&Value> {
        let index = *self.item_indices.get(&item_id)?;
        self.document.get("items")?.get(index)
    }

    pub fn goal(&self, goal_id: i64) -> Option<&Value> {
        let index = *self.goal_indices.get(&goal_id)?;
        self.document.get("goals")?.get(index)
    }

    pub fn item_name(&self, item_id: i64) -> Option<&str> {
        self.item(item_id)?.get("name")?.as_str()
    }

    pub fn item_type(&self, item_id: i64) -> Option<&str> {
        self.item(item_id)?.get("type")?.as_str()
    }

    pub fn contains_item(&self, item_id: i64) -> bool {
        self.item_indices.contains_key(&item_id)
    }

    pub fn item_properties(&self, item_id: i64) -> Value {
        self.item(item_id)
            .and_then(|item| item.get("properties"))
            .and_then(Value::as_str)
            .and_then(|encoded| serde_json::from_str::<Value>(encoded).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn weekly_reward_length(&self) -> usize {
        let mut length = 1usize;
        if let Some(rewards) = self
            .document
            .get("globals")
            .and_then(|globals| globals.get("MONDAY_BONUS_REWARDS"))
            .and_then(Value::as_array)
        {
            for reward in rewards {
                if let Some(values) = reward.get("value").and_then(Value::as_array) {
                    length = length.max(values.len());
                }
            }
        }
        length
    }

    pub fn premium_days(&self, package_index: usize) -> i64 {
        let Some(packages) = self
            .document
            .get("globals")
            .and_then(|globals| globals.get("PREMIUM_ACCOUNTS"))
            .and_then(Value::as_array)
        else {
            return 0;
        };
        if packages.is_empty() {
            return 0;
        }
        let index = package_index.min(packages.len() - 1);
        packages[index]
            .get("time")
            .and_then(as_i64)
            .unwrap_or(0)
    }

    pub fn collection_prize(&self, collection_id: usize) -> Option<Value> {
        let index = collection_id.saturating_sub(1);
        let encoded = self
            .document
            .get("collections")?
            .get(index)?
            .get("prize")?;
        match encoded {
            Value::String(text) => serde_json::from_str(text).ok(),
            value => Some(value.clone()),
        }
    }

    /// True only for placeable building records in the preserved catalogue.
    /// This is used by the non-combat offline construction layer.
    pub fn is_building(&self, item_id: i64) -> bool {
        self.item_type(item_id) == Some("b")
    }

    pub fn building_dimensions(&self, item_id: i64) -> Option<(i64, i64)> {
        let item = self.item(item_id)?;
        let width = item.get("width").and_then(as_i64)?;
        let height = item.get("height").and_then(as_i64)?;
        Some((width, height))
    }

    pub fn sprite_path(&self, item_id: i64) -> Option<String> {
        let image_name = self.item(item_id)?.get("img_name")?.as_str()?;
        if image_name.is_empty() || image_name.contains('/') || image_name.contains('\\') {
            return None;
        }
        Some(format!("sprites/{image_name}.swf"))
    }

    pub fn thumbnail_path(&self, item_id: i64) -> Option<String> {
        let image_name = self.item(item_id)?.get("img_name")?.as_str()?;
        if image_name.is_empty() || image_name.contains('/') || image_name.contains('\\') {
            return None;
        }
        Some(format!("thumbs/{image_name}.jpg"))
    }

    pub fn building_sprite_path(&self, item_id: i64) -> Option<String> {
        self.is_building(item_id).then(|| self.sprite_path(item_id)).flatten()
    }

    pub fn building_thumbnail_path(&self, item_id: i64) -> Option<String> {
        self.is_building(item_id).then(|| self.thumbnail_path(item_id)).flatten()
    }

    pub fn item_min_level(&self, item_id: i64) -> Option<i64> {
        self.item(item_id)?.get("min_level").and_then(as_i64)
    }

    pub fn building_ids_for_level(&self, level: i64) -> Vec<i64> {
        self.document
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| {
                item.get("type").and_then(Value::as_str) == Some("b")
                    && item
                        .get("in_store")
                        .and_then(as_i64)
                        .is_some_and(|enabled| enabled != 0)
                    && item
                        .get("min_level")
                        .and_then(as_i64)
                        .is_some_and(|required| required <= level)
            })
            .filter_map(|item| item.get("id").and_then(as_i64))
            .collect()
    }

    pub fn level_for_xp(&self, xp: i64) -> i64 {
        let mut level = 0_i64;
        if let Some(levels) = self.document.get("levels").and_then(Value::as_array) {
            for (index, record) in levels.iter().enumerate() {
                let required = record
                    .get("exp_required")
                    .and_then(as_i64)
                    .unwrap_or(i64::MAX);
                if required > xp {
                    return index.saturating_sub(1) as i64;
                }
                level = index as i64;
            }
        }
        level
    }

    pub fn xp_required_for_level(&self, level: usize) -> Option<i64> {
        self.document
            .get("levels")?
            .get(level)?
            .get("exp_required")
            .and_then(as_i64)
    }
}

fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
}


fn apply_json_patch(document: &mut Value, patch: &Value) -> Result<(), String> {
    let operations = patch
        .as_array()
        .ok_or_else(|| "JSON Patch must be an array".to_owned())?;

    for (operation_index, operation) in operations.iter().enumerate() {
        let op = operation
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("patch operation {operation_index} is missing op"))?;
        let pointer = operation
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("patch operation {operation_index} is missing path"))?;
        let parts = parse_json_pointer(pointer)?;

        match op {
            "add" => {
                let value = operation
                    .get("value")
                    .cloned()
                    .ok_or_else(|| format!("patch operation {operation_index} is missing value"))?;
                patch_add(document, &parts, value)?;
            }
            "replace" => {
                let value = operation
                    .get("value")
                    .cloned()
                    .ok_or_else(|| format!("patch operation {operation_index} is missing value"))?;
                patch_replace(document, &parts, value)?;
            }
            "remove" => patch_remove(document, &parts)?,
            "test" => {
                let expected = operation
                    .get("value")
                    .ok_or_else(|| format!("patch operation {operation_index} is missing value"))?;
                let actual = pointer_get(document, &parts)?;
                if actual != expected {
                    return Err(format!("JSON Patch test failed at {pointer}"));
                }
            }
            _ => return Err(format!("unsupported JSON Patch operation: {op}")),
        }
    }
    Ok(())
}

fn parse_json_pointer(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err("JSON Pointer must begin with '/'".to_owned());
    }
    pointer
        .split('/')
        .skip(1)
        .map(|part| {
            let mut decoded = String::new();
            let mut chars = part.chars();
            while let Some(character) = chars.next() {
                if character == '~' {
                    match chars.next() {
                        Some('0') => decoded.push('~'),
                        Some('1') => decoded.push('/'),
                        _ => return Err("Invalid JSON Pointer escape".to_owned()),
                    }
                } else {
                    decoded.push(character);
                }
            }
            Ok(decoded)
        })
        .collect()
}

fn pointer_get<'a>(document: &'a Value, parts: &[String]) -> Result<&'a Value, String> {
    let mut current = document;
    for part in parts {
        current = match current {
            Value::Array(items) => {
                let index = parse_array_index(part, false)?;
                items.get(index).ok_or_else(|| "JSON Pointer array index is out of range".to_owned())?
            }
            Value::Object(object) => object
                .get(part)
                .ok_or_else(|| format!("JSON Pointer key '{part}' was not found"))?,
            _ => return Err("JSON Pointer traversed a non-container value".to_owned()),
        };
    }
    Ok(current)
}

fn pointer_parent_mut<'a>(document: &'a mut Value, parts: &[String]) -> Result<(&'a mut Value, String), String> {
    let (last, parents) = parts
        .split_last()
        .ok_or_else(|| "Root replacement is not supported by this patch adapter".to_owned())?;
    let mut current = document;
    for part in parents {
        current = match current {
            Value::Array(items) => {
                let index = parse_array_index(part, false)?;
                items.get_mut(index).ok_or_else(|| "JSON Pointer array index is out of range".to_owned())?
            }
            Value::Object(object) => object
                .get_mut(part)
                .ok_or_else(|| format!("JSON Pointer key '{part}' was not found"))?,
            _ => return Err("JSON Pointer traversed a non-container value".to_owned()),
        };
    }
    Ok((current, last.clone()))
}

fn parse_array_index(value: &str, allow_end: bool) -> Result<usize, String> {
    if allow_end && value == "-" {
        return Ok(usize::MAX);
    }
    value
        .parse::<usize>()
        .map_err(|_| format!("Invalid JSON Patch array index: {value}"))
}

fn patch_add(document: &mut Value, parts: &[String], value: Value) -> Result<(), String> {
    let (parent, key) = pointer_parent_mut(document, parts)?;
    match parent {
        Value::Object(object) => {
            object.insert(key, value);
            Ok(())
        }
        Value::Array(items) => {
            let index = parse_array_index(&key, true)?;
            if index == usize::MAX {
                items.push(value);
                Ok(())
            } else if index <= items.len() {
                items.insert(index, value);
                Ok(())
            } else {
                Err("JSON Patch add index is out of range".to_owned())
            }
        }
        _ => Err("JSON Patch parent is not a container".to_owned()),
    }
}

fn patch_replace(document: &mut Value, parts: &[String], value: Value) -> Result<(), String> {
    let (parent, key) = pointer_parent_mut(document, parts)?;
    match parent {
        Value::Object(object) => {
            let target = object
                .get_mut(&key)
                .ok_or_else(|| format!("JSON Patch replace key '{key}' was not found"))?;
            *target = value;
            Ok(())
        }
        Value::Array(items) => {
            let index = parse_array_index(&key, false)?;
            let target = items
                .get_mut(index)
                .ok_or_else(|| "JSON Patch replace index is out of range".to_owned())?;
            *target = value;
            Ok(())
        }
        _ => Err("JSON Patch parent is not a container".to_owned()),
    }
}

fn patch_remove(document: &mut Value, parts: &[String]) -> Result<(), String> {
    let (parent, key) = pointer_parent_mut(document, parts)?;
    match parent {
        Value::Object(object) => object
            .remove(&key)
            .map(|_| ())
            .ok_or_else(|| format!("JSON Patch remove key '{key}' was not found")),
        Value::Array(items) => {
            let index = parse_array_index(&key, false)?;
            if index < items.len() {
                items.remove(index);
                Ok(())
            } else {
                Err("JSON Patch remove index is out of range".to_owned())
            }
        }
        _ => Err("JSON Patch parent is not a container".to_owned()),
    }
}


fn remove_duplicate_items(document: &mut Value) -> Result<(), String> {
    let items = document
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "Game catalogue is missing the items array".to_owned())?;

    // The preservation loader keeps the latest occurrence of a duplicate ID.
    let mut seen = std::collections::HashSet::new();
    let mut unique_reversed = Vec::with_capacity(items.len());
    for item in items.iter().rev() {
        let id = item.get("id").and_then(as_i64);
        if let Some(id) = id {
            if seen.insert(id) {
                unique_reversed.push(item.clone());
            }
        } else {
            unique_reversed.push(item.clone());
        }
    }
    unique_reversed.reverse();
    *items = unique_reversed;
    Ok(())
}
