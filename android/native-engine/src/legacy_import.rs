//! Legacy Social Wars JSON save importer and authoritative command verification helpers.
//!
//! Supports importing original Flash/offline-core save files (`playerInfo`, `maps[i].items`
//! 8-element tuples, `privateState.inventoryItems`, `completed_research`, `completed_campaigns`,
//! `claimed_goals`, `xp`, `level`) directly into the native Rust `World`, plus deterministic
//! state checksums and replay-protected command envelopes.

use crate::{
    BuildingInstance, GridPoint, NativeCatalog, ResourceBundle, UnitInstance, World,
    PLAYER_NEUTRAL, PLAYER_SELF,
};
use crate::research;
use crate::campaign;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyImportReport {
    pub imported_buildings: usize,
    pub imported_units: usize,
    pub skipped_items: usize,
    pub world_width: u16,
    pub world_height: u16,
    #[serde(default)]
    pub imported_inventory: usize,
    #[serde(default)]
    pub imported_research: usize,
    #[serde(default)]
    pub imported_campaigns: usize,
    #[serde(default)]
    pub imported_goals: usize,
}

/// Parse an original Social Wars JSON save (`maps[]`, `playerInfo`, `privateState`) into a
/// validated native `World`. Unknown item IDs or out-of-bounds/overlapping entries are skipped
/// safely and counted in `LegacyImportReport` rather than corrupting map invariants.
pub fn import_legacy_save_to_world(
    raw_json: &str,
    catalog: &NativeCatalog,
) -> Result<(World, LegacyImportReport), String> {
    let root: Value = serde_json::from_str(raw_json)
        .map_err(|error| format!("Invalid legacy save JSON: {error}"))?;

    let default_map_index = root
        .get("playerInfo")
        .and_then(|player| as_i64(player.get("default_map")))
        .and_then(|index| usize::try_from(index).ok())
        .unwrap_or(0);

    let map = root
        .get("maps")
        .and_then(Value::as_array)
        .and_then(|maps| maps.get(default_map_index).or_else(|| maps.first()))
        .unwrap_or(&root);

    let cash = root
        .get("playerInfo")
        .and_then(|player| as_i64(player.get("cash")))
        .or_else(|| as_i64(map.get("cash")))
        .unwrap_or(0)
        .max(0);
    let gold = as_i64(map.get("gold"))
        .or_else(|| as_i64(map.get("coins")))
        .unwrap_or(0)
        .max(0);
    let wood = as_i64(map.get("wood")).unwrap_or(0).max(0);
    let oil = as_i64(map.get("oil")).unwrap_or(0).max(0);
    let steel = as_i64(map.get("steel")).unwrap_or(0).max(0);
    let xp = as_i64(map.get("xp"))
        .and_then(|value| u64::try_from(value).ok())
        .unwrap_or(0);
    let mut level = as_i64(map.get("level"))
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or(0);

    let raw_items = extract_legacy_items(map)?;
    let mut max_x: i32 = 19;
    let mut max_y: i32 = 19;
    for entry in &raw_items {
        if let Some(def) = catalog.buildings.get(&entry.item_id) {
            max_x = max_x.max(entry.x.saturating_add((def.width as i32).saturating_sub(1)));
            max_y = max_y.max(entry.y.saturating_add((def.height as i32).saturating_sub(1)));
        } else {
            max_x = max_x.max(entry.x);
            max_y = max_y.max(entry.y);
        }
    }
    let width = u16::try_from(max_x.saturating_add(1).clamp(20, 120)).unwrap_or(100);
    let height = u16::try_from(max_y.saturating_add(1).clamp(20, 120)).unwrap_or(100);

    let mut world = World::new(
        width,
        height,
        ResourceBundle {
            gold,
            cash,
            wood,
            oil,
            steel,
        },
    )
    .map_err(|error| error.to_string())?;
    // The original client stores each empire/village name in playerInfo.map_names,
    // indexed by default_map. playerInfo.name is the account display name, not the empire.
    let expansion_count = map
        .get("expansions")
        .and_then(Value::as_array)
        .map(|entries| {
            entries.iter()
                .filter_map(|entry| as_i64(Some(entry)))
                .filter(|id| *id > 0 && *id <= u16::MAX as i64)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        })
        .unwrap_or(0);
    // The original initial village begins with four unlocked plots (35, 36, 45, 46).
    // Count only additional unique expansion IDs from the selected map.
    world.lifetime_expansions_bought = expansion_count.saturating_sub(4) as u64;

    if let Some(name) = root
        .get("playerInfo")
        .and_then(|player| player.get("map_names"))
        .and_then(Value::as_array)
        .and_then(|names| names.get(default_map_index).or_else(|| names.first()))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| {
            !name.is_empty()
                && name.chars().count() <= 24
                && !name.chars().any(char::is_control)
        })
    {
        world.empire_name = name.to_owned();
    }
    world.experience = xp;
    if level == 0 {
        level = catalog
            .levels
            .iter()
            .take_while(|entry| entry.experience_required <= xp)
            .last()
            .map(|entry| entry.number)
            .unwrap_or(1);
    } else if !catalog.levels.is_empty() && level as usize > catalog.levels.len() {
        level = catalog.levels.len() as u16;
    }
    world.level = level.max(1);
    if let Some(last_ts) = as_i64(root.get("last_active_unix_seconds"))
        .or_else(|| as_i64(map.get("timestamp")))
        .and_then(|v| u64::try_from(v).ok())
    {
        world.last_active_unix_seconds = last_ts;
    }

    let mut report = LegacyImportReport {
        imported_buildings: 0,
        imported_units: 0,
        skipped_items: 0,
        world_width: width,
        world_height: height,
        imported_inventory: 0,
        imported_research: 0,
        imported_campaigns: 0,
        imported_goals: 0,
    };

    if let Some(inv_obj) = root
        .get("privateState")
        .and_then(|state| state.get("inventoryItems"))
        .and_then(Value::as_object)
        .or_else(|| map.get("inventory").and_then(Value::as_object))
    {
        for (raw_id, raw_qty) in inv_obj {
            if let (Ok(item_id), Some(qty)) = (raw_id.parse::<i64>(), as_i64(Some(raw_qty))) {
                if item_id > 0 && qty > 0 && catalog.inventory_items.contains_key(&item_id) {
                    if let Ok(qty_u32) = u32::try_from(qty) {
                        world.inventory.insert(item_id, qty_u32);
                        report.imported_inventory += 1;
                    }
                }
            }
        }
    }

    // Import completed research if present in root or privateState
    if let Some(research_val) = root
        .get("completed_research")
        .or_else(|| root.get("privateState").and_then(|s| s.get("completed_research")))
        .and_then(Value::as_array)
    {
        for entry in research_val {
            if let Some(tech_id) = entry.as_str() {
                if research::find_research_tech(tech_id).is_some()
                    && world.completed_research.insert(tech_id.to_owned())
                {
                    report.imported_research += 1;
                }
            }
        }
    }

    // Import completed/claimed campaign stages if present
    if let Some(campaigns_val) = root
        .get("completed_campaigns")
        .or_else(|| root.get("privateState").and_then(|s| s.get("completed_campaigns")))
        .or_else(|| root.get("privateState").and_then(|s| s.get("questsRank")))
    {
        if let Some(arr) = campaigns_val.as_array() {
            for entry in arr {
                if let Some(stage_id) = as_i64(Some(entry)).and_then(|v| u32::try_from(v).ok()) {
                    if campaign::find_campaign_stage(stage_id).is_some()
                        && world.completed_campaigns.insert(stage_id)
                    {
                        world.claimed_campaigns.insert(stage_id);
                        report.imported_campaigns += 1;
                    }
                }
            }
        } else if let Some(obj) = campaigns_val.as_object() {
            for raw_id in obj.keys() {
                if let Ok(stage_id) = raw_id.parse::<u32>() {
                    if campaign::find_campaign_stage(stage_id).is_some()
                        && world.completed_campaigns.insert(stage_id)
                    {
                        world.claimed_campaigns.insert(stage_id);
                        report.imported_campaigns += 1;
                    }
                }
            }
        }
    }

    // Import claimed goals if present
    if let Some(goals_val) = root
        .get("claimed_goals")
        .or_else(|| root.get("privateState").and_then(|s| s.get("completedGoals")))
        .or_else(|| root.get("privateState").and_then(|s| s.get("goals")))
        .and_then(Value::as_array)
    {
        for entry in goals_val {
            if let Some(goal_id) = as_i64(Some(entry)) {
                if catalog.goals.iter().any(|g| g.id == goal_id) && world.claimed_goals.insert(goal_id) {
                    report.imported_goals += 1;
                }
            }
        }
    }

    for item in raw_items {
        if item.x < 0 || item.y < 0 || item.owner > PLAYER_NEUTRAL {
            report.skipped_items += 1;
            continue;
        }
        if let Some(def) = catalog.buildings.get(&item.item_id) {
            let rotated = (item.orientation % 2) != 0;
            let (fw, fh) = if rotated {
                (def.height, def.width)
            } else {
                (def.width, def.height)
            };
            if fw == 0
                || fh == 0
                || item.x as u32 + fw as u32 > width as u32
                || item.y as u32 + fh as u32 > height as u32
            {
                report.skipped_items += 1;
                continue;
            }
            let pos = GridPoint { x: item.x, y: item.y };
            let overlaps_building = world.buildings.values().any(|other| {
                pos.x < other.position.x + other.footprint_width as i32
                    && pos.x + fw as i32 > other.position.x
                    && pos.y < other.position.y + other.footprint_height as i32
                    && pos.y + fh as i32 > other.position.y
            });
            let overlaps_unit = world.units.values().any(|unit| {
                unit.position.x >= pos.x
                    && unit.position.y >= pos.y
                    && unit.position.x < pos.x + fw as i32
                    && unit.position.y < pos.y + fh as i32
            });
            if overlaps_building || overlaps_unit {
                report.skipped_items += 1;
                continue;
            }
            let instance_id = world.next_instance_id;
            world.next_instance_id = instance_id.saturating_add(1);
            let health = item
                .health
                .filter(|hp| *hp > 0 && *hp <= def.max_health)
                .unwrap_or(def.max_health);
            world.buildings.insert(
                instance_id,
                BuildingInstance {
                    instance_id,
                    definition_id: def.id,
                    position: pos,
                    rotation_quadrants: (item.orientation.rem_euclid(4)) as u8,
                    footprint_width: fw,
                    footprint_height: fh,
                    health,
                    level: 1,
                    owner: item.owner,
                    collections_used: 0,
                    last_collected_at: item.timestamp,
                    construction_started_at: 0,
                    construction_complete_at: 0,
                    construction_xp_pending: false,
                    attack_cooldown: 0,
                },
            );
            report.imported_buildings += 1;
        } else if let Some(def) = catalog.units.get(&item.item_id) {
            if item.x >= width as i32 || item.y >= height as i32 {
                report.skipped_items += 1;
                continue;
            }
            let pos = GridPoint { x: item.x, y: item.y };
            let occupied_building = world.buildings.values().any(|other| {
                pos.x >= other.position.x
                    && pos.y >= other.position.y
                    && pos.x < other.position.x + other.footprint_width as i32
                    && pos.y < other.position.y + other.footprint_height as i32
            });
            let occupied_unit = world.units.values().any(|unit| unit.position == pos);
            if occupied_building || occupied_unit {
                report.skipped_items += 1;
                continue;
            }
            let instance_id = world.next_instance_id;
            world.next_instance_id = instance_id.saturating_add(1);
            let health = item
                .health
                .filter(|hp| *hp > 0 && *hp <= def.max_health)
                .unwrap_or(def.max_health);
            world.units.insert(
                instance_id,
                UnitInstance {
                    instance_id,
                    definition_id: def.id,
                    position: pos,
                    health,
                    target_building: None,
                    target_unit: None,
                    movement_target: None,
                    attack_cooldown: 0,
                    owner: item.owner,
                },
            );
            report.imported_units += 1;
        } else {
            report.skipped_items += 1;
        }
    }

    Ok((world, report))
}

struct ParsedLegacyItem {
    item_id: i64,
    x: i32,
    y: i32,
    timestamp: u64,
    orientation: i64,
    owner: u8,
    health: Option<u32>,
}

fn extract_legacy_items(map: &Value) -> Result<Vec<ParsedLegacyItem>, String> {
    let Some(items_val) = map.get("items") else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    if let Some(obj) = items_val.as_object() {
        for value in obj.values() {
            if let Some(parsed) = parse_item_entry(value) {
                out.push(parsed);
            }
        }
    } else if let Some(arr) = items_val.as_array() {
        for value in arr {
            if let Some(parsed) = parse_item_entry(value) {
                out.push(parsed);
            }
        }
    } else {
        return Err("Legacy save map.items must be an object or array".to_owned());
    }
    Ok(out)
}

fn parse_item_entry(value: &Value) -> Option<ParsedLegacyItem> {
    if let Some(tuple) = value.as_array() {
        if tuple.len() < 8 {
            return None;
        }
        let item_id = as_i64(tuple.first())?;
        let x = i32::try_from(as_i64(tuple.get(1))?).ok()?;
        let y = i32::try_from(as_i64(tuple.get(2))?).ok()?;
        let timestamp = as_i64(tuple.get(3)).unwrap_or(0).max(0) as u64;
        let orientation = as_i64(tuple.get(4)).unwrap_or(0);
        let owner_raw = as_i64(tuple.get(7)).unwrap_or(PLAYER_SELF as i64);
        let owner = u8::try_from(owner_raw).ok()?;
        let health = tuple
            .get(6)
            .and_then(|attrs| as_i64(attrs.get("life")))
            .and_then(|hp| u32::try_from(hp).ok());
        Some(ParsedLegacyItem {
            item_id,
            x,
            y,
            timestamp,
            orientation,
            owner,
            health,
        })
    } else if let Some(obj) = value.as_object() {
        let item_id = as_i64(obj.get("item_id").or_else(|| obj.get("id")))?;
        let x = i32::try_from(as_i64(obj.get("x"))?).ok()?;
        let y = i32::try_from(as_i64(obj.get("y"))?).ok()?;
        let timestamp = as_i64(obj.get("timestamp")).unwrap_or(0).max(0) as u64;
        let orientation = as_i64(obj.get("orientation").or_else(|| obj.get("rotation"))).unwrap_or(0);
        let owner = u8::try_from(as_i64(obj.get("owner")).unwrap_or(PLAYER_SELF as i64)).ok()?;
        let health = as_i64(obj.get("life")).and_then(|hp| u32::try_from(hp).ok());
        Some(ParsedLegacyItem {
            item_id,
            x,
            y,
            timestamp,
            orientation,
            owner,
            health,
        })
    } else {
        None
    }
}

fn as_i64(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
}

/// Deterministic 64-bit FNV-1a checksum across authoritative `World` simulation state.
/// Used by multiplayer/anti-cheat verification to detect state divergence or client tampering.
pub fn world_state_checksum(world: &World) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;

    #[inline]
    fn mix(hash: &mut u64, value: u64) {
        for byte in value.to_le_bytes() {
            *hash ^= byte as u64;
            *hash = hash.wrapping_mul(FNV_PRIME);
        }
    }

    let mut hash = FNV_OFFSET;
    mix(&mut hash, world.width as u64);
    mix(&mut hash, world.height as u64);
    mix(&mut hash, world.resources.gold as u64);
    mix(&mut hash, world.resources.cash as u64);
    mix(&mut hash, world.resources.wood as u64);
    mix(&mut hash, world.resources.oil as u64);
    mix(&mut hash, world.resources.steel as u64);
    mix(&mut hash, world.experience);
    mix(&mut hash, world.level as u64);
    mix(&mut hash, world.empire_name.len() as u64);
    for byte in world.empire_name.as_bytes() {
        *hash ^= *byte as u64;
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
    // Persisted quest/event counters are authoritative gameplay state and must
    // participate in deterministic checksums just like spendable resources.
    mix(&mut hash, world.lifetime_collected_resources.gold as u64);
    mix(&mut hash, world.lifetime_collected_resources.cash as u64);
    mix(&mut hash, world.lifetime_collected_resources.wood as u64);
    mix(&mut hash, world.lifetime_collected_resources.oil as u64);
    mix(&mut hash, world.lifetime_collected_resources.steel as u64);
    mix(&mut hash, world.lifetime_collection_events.gold as u64);
    mix(&mut hash, world.lifetime_collection_events.cash as u64);
    mix(&mut hash, world.lifetime_collection_events.wood as u64);
    mix(&mut hash, world.lifetime_collection_events.oil as u64);
    mix(&mut hash, world.lifetime_collection_events.steel as u64);
    mix(&mut hash, world.lifetime_units_trained.len() as u64);
    for (definition_id, count) in &world.lifetime_units_trained {
        mix(&mut hash, *definition_id as u64);
        mix(&mut hash, *count);
    }
    mix(&mut hash, world.lifetime_expansions_bought);
    mix(&mut hash, world.lifetime_group_move_orders);
    mix(&mut hash, world.lifetime_trees_harvested);
    mix(&mut hash, world.enemy_buildings_destroyed);
    mix(&mut hash, world.enemy_units_defeated);
    mix(&mut hash, world.trolls_defeated);
    mix(&mut hash, world.tick);
    mix(&mut hash, world.command_seq);
    mix(&mut hash, world.buildings.len() as u64);
    for b in world.buildings.values() {
        mix(&mut hash, b.instance_id);
        mix(&mut hash, b.definition_id as u64);
        mix(&mut hash, b.position.x as u64);
        mix(&mut hash, b.position.y as u64);
        mix(&mut hash, b.health as u64);
        mix(&mut hash, b.owner as u64);
    }
    mix(&mut hash, world.units.len() as u64);
    for u in world.units.values() {
        mix(&mut hash, u.instance_id);
        mix(&mut hash, u.definition_id as u64);
        mix(&mut hash, u.position.x as u64);
        mix(&mut hash, u.position.y as u64);
        mix(&mut hash, u.health as u64);
        mix(&mut hash, u.owner as u64);
    }
    mix(&mut hash, world.completed_research.len() as u64);
    mix(&mut hash, world.completed_campaigns.len() as u64);
    mix(&mut hash, world.claimed_goals.len() as u64);
    hash
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VerifiedCommandKind {
    PlaceBuilding { definition_id: i64, x: i32, y: i32, rotation: u8, timestamp: u64 },
    MoveBuilding { building_id: u64, x: i32, y: i32 },
    CollectBuilding { building_id: u64, timestamp: u64 },
    CollectAllReady { timestamp: u64 },
    TrainUnit { definition_id: i64, x: i32, y: i32, timestamp: u64 },
    OrderMove { unit_id: u64, x: i32, y: i32 },
    OrderMoveGroup { unit_ids: Vec<u64>, x: i32, y: i32 },
    OrderAttackBuilding { unit_id: u64, target_building_id: u64 },
    OrderAttackUnit { unit_id: u64, target_unit_id: u64 },
    StartResearch { tech_id: String, timestamp: u64 },
    StartCampaign { stage_id: u32, timestamp: u64 },
    ClaimGoal { goal_id: i64 },
    SetEmpireName { name: String },
    AdvanceTick,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub seq: u64,
    pub command: VerifiedCommandKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandReceipt {
    pub seq: u64,
    pub checksum_before: u64,
    pub checksum_after: u64,
}
