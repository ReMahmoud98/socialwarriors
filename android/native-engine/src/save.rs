//! Versioned persistence for the native world model.

use crate::{World, ENGINE_PROTOCOL_VERSION, MIN_SUPPORTED_SAVE_VERSION};
use serde::{Deserialize, Serialize};

pub const MAX_SAVE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SaveEnvelope {
    schema_version: u32,
    world: World,
}

pub fn encode(world: &World) -> Result<String, SaveError> {
    encode_with_limit(world, MAX_SAVE_BYTES)
}

fn encode_with_limit(world: &World, limit: usize) -> Result<String, SaveError> {
    validate_world(world)?;
    let encoded = serde_json::to_string_pretty(&SaveEnvelope {
        schema_version: ENGINE_PROTOCOL_VERSION,
        world: world.clone(),
    }).map_err(|error| SaveError::InvalidJson(error.to_string()))?;
    if encoded.len() > limit {
        return Err(SaveError::PayloadTooLarge { actual: encoded.len(), limit });
    }
    Ok(encoded)
}

pub fn decode(input: &str) -> Result<World, SaveError> {
    decode_with_limit(input, MAX_SAVE_BYTES)
}

fn decode_with_limit(input: &str, limit: usize) -> Result<World, SaveError> {
    if input.len() > limit {
        return Err(SaveError::PayloadTooLarge { actual: input.len(), limit });
    }
    let header: serde_json::Value = serde_json::from_str(input)
        .map_err(|error| SaveError::InvalidJson(error.to_string()))?;
    let version = header.get("schema_version").and_then(serde_json::Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| SaveError::InvalidJson("missing or invalid schema_version".to_owned()))?;
    if !(MIN_SUPPORTED_SAVE_VERSION..=ENGINE_PROTOCOL_VERSION).contains(&version) {
        return Err(SaveError::UnsupportedVersion(version));
    }
    let envelope: SaveEnvelope = serde_json::from_value(header)
        .map_err(|error| SaveError::InvalidJson(error.to_string()))?;
    validate_world(&envelope.world)?;
    Ok(envelope.world)
}

fn validate_world(world: &World) -> Result<(), SaveError> {
    if world.width == 0 || world.height == 0 {
        return Err(SaveError::InvalidWorld("zero-sized map".to_owned()));
    }
    for (id, building) in &world.buildings {
        if *id != building.instance_id || building.footprint_width == 0 || building.footprint_height == 0
            || building.owner > crate::PLAYER_NEUTRAL
        {
            return Err(SaveError::InvalidWorld(format!("invalid building instance {id}")));
        }
        if building.health == 0
            || building.position.x < 0
            || building.position.y < 0
            || building.position.x as u32 + building.footprint_width as u32 > world.width as u32
            || building.position.y as u32 + building.footprint_height as u32 > world.height as u32
        {
            return Err(SaveError::InvalidWorld(format!("building {id} is outside the map or destroyed")));
        }
    }
    let buildings: Vec<_> = world.buildings.values().collect();
    for (index, a) in buildings.iter().enumerate() {
        for b in buildings.iter().skip(index + 1) {
            let overlap = a.position.x < b.position.x + b.footprint_width as i32
                && a.position.x + a.footprint_width as i32 > b.position.x
                && a.position.y < b.position.y + b.footprint_height as i32
                && a.position.y + a.footprint_height as i32 > b.position.y;
            if overlap {
                return Err(SaveError::InvalidWorld(format!(
                    "buildings {} and {} overlap", a.instance_id, b.instance_id
                )));
            }
        }
    }
    let mut occupied_unit_cells = std::collections::BTreeSet::new();
    for (id, unit) in &world.units {
        if *id != unit.instance_id
            || unit.owner > crate::PLAYER_NEUTRAL
            || unit.health == 0
            || unit.position.x < 0
            || unit.position.y < 0
            || unit.position.x >= world.width as i32
            || unit.position.y >= world.height as i32
            || !occupied_unit_cells.insert(unit.position)
        {
            return Err(SaveError::InvalidWorld(format!("invalid unit instance {id}")));
        }
        if world.buildings.values().any(|building| {
            unit.position.x >= building.position.x
                && unit.position.y >= building.position.y
                && unit.position.x < building.position.x + building.footprint_width as i32
                && unit.position.y < building.position.y + building.footprint_height as i32
        }) {
            return Err(SaveError::InvalidWorld(format!("unit {id} overlaps a building")));
        }
        if let Some(target) = unit.movement_target {
            if target.x < 0 || target.y < 0
                || target.x >= world.width as i32 || target.y >= world.height as i32
                || target == unit.position
                || world.buildings.values().any(|building| {
                    target.x >= building.position.x
                        && target.y >= building.position.y
                        && target.x < building.position.x + building.footprint_width as i32
                        && target.y < building.position.y + building.footprint_height as i32
                })
                || world.units.values().any(|other| {
                    other.instance_id != *id
                        && (other.position == target || other.movement_target == Some(target))
                })
            {
                return Err(SaveError::InvalidWorld(format!("invalid movement target for unit {id}")));
            }
        }
    }
    for (worker_id, job) in &world.worker_jobs {
        let Some(worker) = world.units.get(worker_id) else {
            return Err(SaveError::InvalidWorld(format!(
                "worker production job references missing worker {worker_id}"
            )));
        };
        if *worker_id != job.worker_instance_id
            || worker.owner != job.owner
            || world.buildings.get(&job.building_instance_id)
                .is_none_or(|building| building.owner != job.owner)
            || job.owner != crate::PLAYER_SELF
            || job.started_at == 0
            || job.completes_at <= job.started_at
            || job.amount <= 0
            || job.multiplier_milli == 0
        {
            return Err(SaveError::InvalidWorld(format!(
                "invalid worker production job for worker {worker_id}"
            )));
        }
    }
    if world.inventory.iter().any(|(item_id, quantity)| *item_id <= 0 || *quantity == 0) {
        return Err(SaveError::InvalidWorld(
            "inventory contains a non-positive item ID or quantity".to_owned()
        ));
    }
    if world.resources.gold < 0 || world.resources.cash < 0
        || world.resources.wood < 0 || world.resources.oil < 0 || world.resources.steel < 0
    {
        return Err(SaveError::InvalidWorld("negative resource balance".to_owned()));
    }
    for item in &world.training_queue {
        if item.queue_id == 0 || item.owner > crate::PLAYER_NEUTRAL || item.started_at == 0 {
            return Err(SaveError::InvalidWorld("invalid training queue entry".to_owned()));
        }
    }
    if let Some(job) = &world.active_research {
        if job.tech_id.trim().is_empty() || job.started_at == 0 || job.completes_at < job.started_at {
            return Err(SaveError::InvalidWorld("invalid active research job".to_owned()));
        }
    }
    let max_id = world.buildings.keys().chain(world.units.keys()).copied().max().unwrap_or(0);
    if world.next_instance_id <= max_id {
        return Err(SaveError::InvalidWorld("next instance ID is not monotonic".to_owned()));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    InvalidJson(String),
    UnsupportedVersion(u32),
    PayloadTooLarge { actual: usize, limit: usize },
    InvalidWorld(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SaveError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BuildingDefinition, GridPoint, ResourceBundle};


    #[test]
    fn encode_rejects_payload_above_android_save_limit() {
        let world = World::new(8, 8, ResourceBundle::default()).unwrap();
        assert!(matches!(
            encode_with_limit(&world, 1),
            Err(SaveError::PayloadTooLarge { actual, limit: 1 }) if actual > 1
        ));
    }

    #[test]
    fn decode_rejects_oversized_payload_before_json_parsing() {
        let oversized = "not-json".repeat(8);
        assert!(matches!(
            decode_with_limit(&oversized, 4),
            Err(SaveError::PayloadTooLarge { actual, limit: 4 }) if actual == oversized.len()
        ));
    }

    #[test]
    fn world_round_trips_through_versioned_save() {
        let mut world = World::new(12, 12, ResourceBundle {
            gold: 500, cash: 20, wood: 300, oil: 100, steel: 80,
        }).unwrap();
        let house = BuildingDefinition {
            id: 1, name: "House".to_owned(), width: 2, height: 2, max_health: 180, min_level: 1, in_store: false, category_id: 0, subcategory_id: 0, display_order: 0, build_time_seconds: 0,
            cost: ResourceBundle::default(), sprite_key: "sprites/house.swf".to_owned(),
            experience_reward: 0, trains_unit_ids: Vec::new(), upgrade_to: None,
            upgrade_inventory_requirements: std::collections::BTreeMap::new(), population: 0,
            unit_capacity: 0, grants_population: false, raises_population_cap: false,
            is_farm: false, is_decoration: false, is_wonder: false,
            is_silo: false, is_depot: false, collect_amount: 0, collect_resource: None, collect_experience: 0,
            activation_seconds: 0, max_collects: 0, attack_damage: 0, attack_range: 0,
        };
        world.place_building(&house, GridPoint { x: 2, y: 3 }, 0).unwrap();
        world.advance_tick().unwrap();
        let encoded = encode(&world).unwrap();
        let restored = decode(&encoded).unwrap();
        assert_eq!(restored, world);
    }

    #[test]
    fn restores_older_v1_saves_and_upgrades_to_current_version() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let house = BuildingDefinition {
            id: 1, name: "House".to_owned(), width: 1, height: 1, max_health: 100, min_level: 1, in_store: false, category_id: 0, subcategory_id: 0, display_order: 0, build_time_seconds: 0,
            cost: ResourceBundle::default(), sprite_key: "house".to_owned(),
            experience_reward: 0, trains_unit_ids: Vec::new(), upgrade_to: None,
            upgrade_inventory_requirements: std::collections::BTreeMap::new(), population: 0,
            unit_capacity: 0, grants_population: false, raises_population_cap: false,
            is_farm: false, is_decoration: false, is_wonder: false,
            is_silo: false, is_depot: false, collect_amount: 0, collect_resource: None, collect_experience: 0,
            activation_seconds: 0, max_collects: 0, attack_damage: 0, attack_range: 0,
        };
        world.place_building(&house, GridPoint { x: 1, y: 1 }, 0).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&encode(&world).unwrap()).unwrap();
        json["schema_version"] = serde_json::json!(1);
        let buildings = json["world"]["buildings"].as_object_mut().unwrap();
        let building = buildings.values_mut().next().unwrap();
        building.as_object_mut().unwrap().remove("owner");
        building.as_object_mut().unwrap().remove("collections_used");
        building.as_object_mut().unwrap().remove("last_collected_at");
        json.as_object_mut().unwrap().remove("experience");
        let restored = decode(&json.to_string()).unwrap();
        let restored_building = restored.buildings.values().next().unwrap();
        assert_eq!(restored_building.owner, crate::PLAYER_SELF);
        assert_eq!(restored_building.collections_used, 0);
        assert_eq!(restored_building.last_collected_at, 0);
        assert_eq!(restored.experience, 0);
    }

    #[test]
    fn rejects_building_owner_outside_original_range() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let house = BuildingDefinition {
            id: 1, name: "House".to_owned(), width: 1, height: 1, max_health: 100,
            min_level: 1, in_store: false, category_id: 0, subcategory_id: 0,
            display_order: 0, build_time_seconds: 0,
            cost: ResourceBundle::default(), sprite_key: "house".to_owned(),
            experience_reward: 0, trains_unit_ids: Vec::new(), upgrade_to: None,
            upgrade_inventory_requirements: std::collections::BTreeMap::new(), population: 0,
            unit_capacity: 0, grants_population: false, raises_population_cap: false,
            is_farm: false, is_decoration: false, is_wonder: false,
            is_silo: false, is_depot: false, collect_amount: 0, collect_resource: None,
            collect_experience: 0, activation_seconds: 0, max_collects: 0,
            attack_damage: 0, attack_range: 0,
        };
        let id = world.place_building(&house, GridPoint { x: 1, y: 1 }, 0).unwrap();
        world.buildings.get_mut(&id).unwrap().owner = crate::PLAYER_NEUTRAL + 1;
        assert!(matches!(encode(&world), Err(SaveError::InvalidWorld(_))));
    }

    #[test]
    fn rejects_unit_owner_outside_original_range() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        world.units.insert(1, crate::UnitInstance {
            instance_id: 1, definition_id: 1001,
            position: GridPoint { x: 1, y: 1 }, health: 50,
            target_building: None, target_unit: None, movement_target: None,
            attack_cooldown: 0, owner: crate::PLAYER_NEUTRAL + 1,
        });
        world.next_instance_id = 2;
        assert!(matches!(encode(&world), Err(SaveError::InvalidWorld(_))));
    }

    #[test]
    fn rejects_unknown_save_versions() {
        let source = r#"{"schema_version":999,"world":{}}"#;
        assert_eq!(decode(source), Err(SaveError::UnsupportedVersion(999)));
    }

    #[test]
    fn rejects_corrupt_or_overlapping_world_state() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let house = BuildingDefinition {
            id: 1, name: "House".to_owned(), width: 2, height: 2, max_health: 100, min_level: 1, in_store: false, category_id: 0, subcategory_id: 0, display_order: 0, build_time_seconds: 0,
            cost: ResourceBundle::default(), sprite_key: "house".to_owned(),
            experience_reward: 0, trains_unit_ids: Vec::new(), upgrade_to: None,
            upgrade_inventory_requirements: std::collections::BTreeMap::new(), population: 0,
            unit_capacity: 0, grants_population: false, raises_population_cap: false,
            is_farm: false, is_decoration: false, is_wonder: false,
            is_silo: false, is_depot: false, collect_amount: 0, collect_resource: None, collect_experience: 0,
            activation_seconds: 0, max_collects: 0, attack_damage: 0, attack_range: 0,
        };
        world.place_building(&house, GridPoint { x: 1, y: 1 }, 0).unwrap();
        let second_id = world.next_instance_id;
        world.buildings.insert(second_id, crate::BuildingInstance {
            instance_id: second_id, definition_id: 1, position: GridPoint { x: 2, y: 2 },
            rotation_quadrants: 0, footprint_width: 2, footprint_height: 2,
            health: 100, level: 1, owner: crate::PLAYER_SELF,
            collections_used: 0, last_collected_at: 0,
            construction_started_at: 0, construction_complete_at: 0,
            construction_xp_pending: false, attack_cooldown: 0,
        });
        world.next_instance_id += 1;
        assert!(matches!(encode(&world), Err(SaveError::InvalidWorld(_))));
    }
}
