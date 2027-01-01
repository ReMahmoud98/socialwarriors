//! Imports the preserved Social Wars item catalogue into native definitions.
//! Input must be the fully patched 1.5.4 catalogue produced by the preservation data pipeline.

use crate::{BuildingDefinition, ResourceBundle, ResourceKind, UnitDefinition};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct StorageConfig {
    pub base_resource_limits: ResourceBundle,
    pub limit_per_level_silo: f64,
    /// Original resource-code to catalogue building-ID mapping.
    pub depot_limits: BTreeMap<String, Vec<i64>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProductionOption {
    /// Source-configured worker assignment duration.
    pub duration_seconds: u64,
    /// Multiplier in thousandths (250 = 0.25, 1000 = 1.0).
    pub multiplier_milli: u32,
}

#[derive(Clone, Debug, Default)]
pub struct ProductionConfig {
    pub options: Vec<ProductionOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InventoryItemDefinition {
    pub id: i64,
    pub name: String,
    pub cash_price: i64,
    pub droppable: bool,
    pub drop_rate: u32,
    pub drops_from: u32,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct BuildingCategoryDefinition {
    pub id: u16,
    pub name: String,
    pub subcategories: BTreeMap<u16, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelDefinition {
    /// Original catalogue level number, starting at one.
    pub number: u16,
    pub name: String,
    /// Cumulative experience needed to enter this level.
    pub experience_required: u64,
    pub reward_resource: Option<ResourceKind>,
    pub reward_amount: i64,
}

#[derive(Clone, Debug, Default)]
pub struct NativeCatalog {
    pub buildings: BTreeMap<i64, BuildingDefinition>,
    pub units: BTreeMap<i64, UnitDefinition>,
    pub levels: Vec<LevelDefinition>,
    pub goals: Vec<GoalDefinition>,
    pub inventory_items: BTreeMap<i64, InventoryItemDefinition>,
    pub building_categories: BTreeMap<u16, BuildingCategoryDefinition>,
    pub storage: StorageConfig,
    pub production: ProductionConfig,
    /// Source population granted before per-level and housing bonuses.
    pub start_max_population: u32,
    /// Source hard ceiling for the empire population limit.
    pub max_population_cap: u32,
    /// Source global used in per-level population calculations.
    pub max_population_per_level: u32,
}

impl NativeCatalog {
    /// Loads the exact preserved 1.5.4 catalogue and its ordered compatibility patches.
    /// The JSON files are embedded into the native library at compile time.
    pub fn preserved_154() -> Result<Self, CatalogError> {
        let source = include_str!("../../../config/main.json");
        let patches = [
            include_str!("../../../config/patch/atom_fusion_item.json"),
            include_str!("../../../config/patch/unit_patch.json"),
            include_str!("../../../config/patch/atom_fusion_items_data.json"),
            include_str!("../../../config/patch/atom_fusion_powerup.json"),
            include_str!("../../../config/patch/targets.json"),
        ];
        Self::from_json_with_patches(source, &patches)
    }

    pub fn from_json(input: &str) -> Result<Self, CatalogError> {
        let root: Value = serde_json::from_str(input)
            .map_err(|error| CatalogError::InvalidJson(error.to_string()))?;
        Self::from_document(root)
    }

    pub fn from_json_with_patches(input: &str, patches: &[&str]) -> Result<Self, CatalogError> {
        let mut root: Value = serde_json::from_str(input)
            .map_err(|error| CatalogError::InvalidJson(error.to_string()))?;
        for (index, patch_text) in patches.iter().enumerate() {
            let patch: Value = serde_json::from_str(patch_text)
                .map_err(|error| CatalogError::InvalidPatch(format!("patch {index}: {error}")))?;
            apply_patch(&mut root, &patch)
                .map_err(|error| CatalogError::InvalidPatch(format!("patch {index}: {error}")))?;
        }
        Self::from_document(root)
    }

    fn from_document(root: Value) -> Result<Self, CatalogError> {
        let items = root.get("items").and_then(Value::as_array)
            .ok_or(CatalogError::MissingItems)?;
        let mut catalog = Self::default();
        catalog.levels = parse_levels(root.get("levels"))?;
        catalog.goals = parse_goals(root.get("goals"))?;
        catalog.inventory_items = parse_inventory_items(root.get("inventory_items"))?;
        catalog.building_categories = parse_building_categories(root.get("categories"))?;
        catalog.storage = parse_storage_config(root.get("globals"))?;
        catalog.production = parse_production_config(root.get("globals"))?;
        catalog.start_max_population = number(
            root.get("globals").and_then(|globals| globals.get("START_MAX_POPULATION"))
        ).and_then(|value| u32::try_from(value).ok()).unwrap_or(0);
        catalog.max_population_cap = number(
            root.get("globals").and_then(|globals| globals.get("MAX_POPULATION_CAP"))
        ).and_then(|value| u32::try_from(value).ok()).unwrap_or(0);
        catalog.max_population_per_level = number(
            root.get("globals").and_then(|globals| globals.get("MAX_POPULATION_PER_LEVEL"))
        ).and_then(|value| u32::try_from(value).ok()).unwrap_or(0);

        for (index, item) in items.iter().enumerate() {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
            if kind != "b" && kind != "u" {
                continue;
            }
            let id = number(item.get("id")).ok_or(CatalogError::MissingField { index, field: "id" })?;
            let name = item.get("name").and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or(CatalogError::MissingField { index, field: "name" })?
                .to_owned();
            let sprite_name = item.get("img_name").and_then(Value::as_str)
                .and_then(|value| value.split(',').next())
                .map(str::trim)
                .filter(|value| !value.is_empty() && !value.contains('/') && !value.contains('\\') && !value.contains(".."))
                .ok_or(CatalogError::MissingField { index, field: "img_name" })?;
            let sprite_key = format!("sprites/{sprite_name}.swf");
            let cost = parse_cost(item.get("costs"), index)?;
            let min_level_value = number(item.get("min_level")).unwrap_or(0);
            let min_level = u16::try_from(min_level_value)
                .map_err(|_| CatalogError::InvalidMinimumLevel {
                    index, reason: "min_level must fit a non-negative 16-bit value".to_owned(),
                })?;
            let in_store = number(item.get("in_store")).unwrap_or(0) > 0;
            let category_id = non_negative_u32(item.get("category_id"))
                .and_then(|value| u16::try_from(value).ok()).unwrap_or(0);
            let subcategory_id = non_negative_u32(item.get("subcategory_id"))
                .and_then(|value| u16::try_from(value).ok()).unwrap_or(0);
            let display_order = number(item.get("display_order"))
                .and_then(|value| i32::try_from(value).ok()).unwrap_or(0);
            let build_time_value = number(item.get("build_time")).unwrap_or(0);
            let build_time_seconds = u64::try_from(build_time_value)
                .map_err(|_| CatalogError::InvalidBuildTime {
                    index, reason: "build_time must be a non-negative value".to_owned(),
                })?;
            let experience_reward_value = number(item.get("xp")).unwrap_or(0);
            let experience_reward = u64::try_from(experience_reward_value)
                .map_err(|_| CatalogError::InvalidExperience {
                    index, reason: "xp must be a non-negative value".to_owned(),
                })?;
            let health = number(item.get("life"))
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| *value > 0)
                .ok_or(CatalogError::MissingField { index, field: "life" })?;

            if kind == "b" {
                let width = positive_u16(item.get("width"))
                    .ok_or(CatalogError::MissingField { index, field: "width" })?;
                let height = positive_u16(item.get("height"))
                    .ok_or(CatalogError::MissingField { index, field: "height" })?;
                let collect_amount = number(item.get("collect")).unwrap_or(0);
                if collect_amount < 0 {
                    return Err(CatalogError::InvalidCollect {
                        index, reason: "collect amount cannot be negative".to_owned(),
                    });
                }
                let collect_resource = if collect_amount > 0 {
                    let code = item.get("collect_type").and_then(Value::as_str).unwrap_or_default();
                    Some(ResourceKind::from_catalog_code(code).ok_or_else(|| {
                        CatalogError::InvalidCollect {
                            index, reason: format!("unsupported collect_type '{code}'"),
                        }
                    })?)
                } else {
                    None
                };
                let max_collects_value = number(item.get("max_collects")).unwrap_or(0);
                let max_collects = u32::try_from(max_collects_value)
                    .map_err(|_| CatalogError::InvalidCollect {
                        index, reason: "max_collects must be a non-negative 32-bit value".to_owned(),
                    })?;
                let activation_value = number(item.get("activation")).unwrap_or(0);
                let activation_seconds = u64::try_from(activation_value)
                    .map_err(|_| CatalogError::InvalidCollect {
                        index, reason: "activation must be a non-negative duration".to_owned(),
                    })?;
                let collect_xp_value = number(item.get("collect_xp")).unwrap_or(0);
                let collect_experience = u64::try_from(collect_xp_value)
                    .map_err(|_| CatalogError::InvalidCollect {
                        index, reason: "collect_xp must be a non-negative value".to_owned(),
                    })?;
                let trains_unit_ids = parse_training_ids(item.get("trains_ids"), index)?;
                let upgrade_to = parse_upgrade_target(item.get("upgrades_to"), index)?;
                let upgrade_inventory_requirements =
                    parse_inventory_requirements(item.get("inventory_ids"), index)?;
                let properties = parse_properties(item.get("properties"), index)?;
                let population = non_negative_u64(item.get("population")).unwrap_or(0);
                let unit_capacity = non_negative_u32(item.get("unit_capacity")).unwrap_or(0);
                let grants_population = number(properties.get("grants_population"))
                    .is_some_and(|value| value > 0);
                let raises_population_cap = number(properties.get("raisePopulationCap"))
                    .is_some_and(|value| value > 0);
                let is_farm = number(properties.get("farm")).is_some_and(|value| value > 0);
                let is_decoration = number(properties.get("decoration")).is_some_and(|value| value > 0);
                let is_wonder = number(properties.get("wonder")).is_some_and(|value| value > 0);
                let is_silo = number(properties.get("silo")).is_some_and(|value| value > 0);
                let is_depot = number(properties.get("depot")).is_some_and(|value| value > 0);
                let mut attack_damage = number(item.get("attack"))
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(0);
                let mut attack_range = number(item.get("attack_range"))
                    .and_then(|value| u16::try_from(value).ok())
                    .unwrap_or(0);
                if attack_damage == 0 && (id == 22 || id == 50 || id == 128 || subcategory_id == 21) {
                    attack_damage = match id {
                        22 => 18,
                        50 => 24,
                        128 => 38,
                        _ => 15,
                    };
                    if attack_range == 0 {
                        attack_range = if id == 128 { 7 } else { 5 };
                    }
                }
                let definition = BuildingDefinition {
                    id, name, width, height, max_health: health, min_level,
                    in_store, category_id, subcategory_id, display_order,
                    build_time_seconds, experience_reward, trains_unit_ids, upgrade_to,
                    upgrade_inventory_requirements, population, unit_capacity,
                    grants_population, raises_population_cap, is_farm, is_decoration,
                    is_wonder, is_silo, is_depot, cost, sprite_key, collect_amount,
                    collect_resource, collect_experience,
                    activation_seconds, max_collects, attack_damage, attack_range,
                };
                if catalog.buildings.insert(id, definition).is_some() {
                    return Err(CatalogError::DuplicateId { id, kind: "building" });
                }
            } else {
                let damage = number(item.get("attack"))
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(0);
                let attack_range = number(item.get("attack_range"))
                    .and_then(|value| u16::try_from(value).ok())
                    .unwrap_or(0);
                let move_per_tick = number(item.get("velocity"))
                    .and_then(|value| u16::try_from(value).ok())
                    .unwrap_or(0);
                let properties = parse_properties(item.get("properties"), index)?;
                let is_worker = number(properties.get("worker")).is_some_and(|value| value > 0);
                let is_harvester = number(properties.get("harvester")).is_some_and(|value| value > 0);
                let is_armored = number(properties.get("ft_armored")).is_some_and(|value| value > 0)
                    || number(properties.get("armored")).is_some_and(|value| value > 0);
                let population = non_negative_u32(item.get("population")).unwrap_or(0);
                let lower_name = name.to_ascii_lowercase();
                let lower_sprite = sprite_name.to_ascii_lowercase();
                let is_air = number(properties.get("flying")).is_some_and(|v| v > 0)
                    || number(properties.get("air")).is_some_and(|v| v > 0)
                    || lower_name.contains("helicopter")
                    || lower_name.contains("aircraft")
                    || lower_name.contains("plane")
                    || lower_name.contains("chopper")
                    || lower_sprite.contains("helicopter")
                    || lower_sprite.contains("aircraft");
                let is_naval = !is_air && (
                    number(properties.get("naval")).is_some_and(|v| v > 0)
                        || number(properties.get("water")).is_some_and(|v| v > 0)
                        || lower_name.contains("ship")
                        || lower_name.contains("boat")
                        || lower_name.contains("submarine")
                        || lower_sprite.contains("ship")
                );
                let domain = if is_air {
                    crate::UnitDomain::Air
                } else if is_naval {
                    crate::UnitDomain::Naval
                } else {
                    crate::UnitDomain::Ground
                };
                let definition = UnitDefinition {
                    id, name, max_health: health, population, damage, attack_range,
                    move_per_tick, min_level, experience_reward, cost, sprite_key,
                    is_worker, is_harvester, is_armored, domain,
                };
                if catalog.units.insert(id, definition).is_some() {
                    return Err(CatalogError::DuplicateId { id, kind: "unit" });
                }
            }
        }

        for building in catalog.buildings.values() {
            if let Some(target_id) = building.upgrade_to {
                if let Some(target) = catalog.buildings.get(&target_id) {
                    for item_id in target.upgrade_inventory_requirements.keys() {
                        if !catalog.inventory_items.contains_key(item_id) {
                            return Err(CatalogError::UnknownInventoryItem {
                                building_id: building.id,
                                item_id: *item_id,
                            });
                        }
                    }
                }
                if !catalog.buildings.contains_key(&target_id) {
                    return Err(CatalogError::UnknownUpgradeTarget {
                        building_id: building.id,
                        target_id,
                    });
                }
            }
            for unit_id in &building.trains_unit_ids {
                if !catalog.units.contains_key(unit_id) {
                    return Err(CatalogError::UnknownTrainingUnit {
                        building_id: building.id,
                        unit_id: *unit_id,
                    });
                }
            }
        }

        if catalog.buildings.is_empty() || catalog.units.is_empty() {
            return Err(CatalogError::NoUsableDefinitions);
        }
        Ok(catalog)
    }
}

fn parse_training_ids(value: Option<&Value>, index: usize) -> Result<Vec<i64>, CatalogError> {
    let encoded = value.and_then(Value::as_str).unwrap_or_default();
    let mut ids = Vec::new();
    for token in encoded.split(',').map(str::trim) {
        if token.is_empty() || token == "-1" || token == "0" {
            continue;
        }
        let id = token.parse::<i64>().map_err(|_| CatalogError::InvalidTraining {
            index, reason: format!("invalid training unit ID '{token}'"),
        })?;
        if id < 0 {
            return Err(CatalogError::InvalidTraining {
                index, reason: "training unit IDs must be positive".to_owned(),
            });
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

fn parse_properties(value: Option<&Value>, index: usize) -> Result<Value, CatalogError> {
    let Some(value) = value else { return Ok(Value::Object(Default::default())) };
    let Some(encoded) = value.as_str() else {
        if value.is_null() { return Ok(Value::Object(Default::default())) }
        return Err(CatalogError::InvalidProperties {
            index, reason: "properties must be a JSON object string".to_owned(),
        });
    };
    if encoded.trim().is_empty() || encoded.trim() == "null" {
        return Ok(Value::Object(Default::default()));
    }
    let parsed: Value = serde_json::from_str(encoded).map_err(|error| {
        CatalogError::InvalidProperties {
            index, reason: format!("invalid properties JSON: {error}"),
        }
    })?;
    if !parsed.is_object() {
        return Err(CatalogError::InvalidProperties {
            index, reason: "properties must decode to an object".to_owned(),
        });
    }
    Ok(parsed)
}

fn non_negative_u64(value: Option<&Value>) -> Option<u64> {
    number(value).and_then(|value| u64::try_from(value).ok())
}

fn non_negative_u32(value: Option<&Value>) -> Option<u32> {
    number(value).and_then(|value| u32::try_from(value).ok())
}

fn parse_building_categories(
    value: Option<&Value>,
) -> Result<BTreeMap<u16, BuildingCategoryDefinition>, CatalogError> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Ok(BTreeMap::new());
    };
    let mut categories = BTreeMap::new();
    for (key, entry) in object {
        let id = number(entry.get("id"))
            .or_else(|| key.parse::<i64>().ok())
            .and_then(|id| u16::try_from(id).ok())
            .filter(|id| *id > 0)
            .ok_or_else(|| CatalogError::InvalidBuildingCategories(format!(
                "category key '{key}' has an invalid ID"
            )))?;
        let name = entry.get("name").and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| CatalogError::InvalidBuildingCategories(format!(
                "category {id} has no name"
            )))?
            .to_owned();
        let mut subcategories = BTreeMap::new();
        if let Some(entries) = entry.get("sub").and_then(Value::as_array) {
            for subcategory in entries {
                let sub_id = number(subcategory.get("id"))
                    .and_then(|value| u16::try_from(value).ok())
                    .filter(|value| *value > 0)
                    .ok_or_else(|| CatalogError::InvalidBuildingCategories(format!(
                        "category {id} contains an invalid subcategory ID"
                    )))?;
                let sub_name = subcategory.get("name").and_then(Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .ok_or_else(|| CatalogError::InvalidBuildingCategories(format!(
                        "subcategory {sub_id} in category {id} has no name"
                    )))?
                    .to_owned();
                if subcategories.insert(sub_id, sub_name).is_some() {
                    return Err(CatalogError::InvalidBuildingCategories(format!(
                        "duplicate subcategory ID {sub_id} in category {id}"
                    )));
                }
            }
        }
        if categories.insert(id, BuildingCategoryDefinition {
            id,
            name,
            subcategories,
        }).is_some() {
            return Err(CatalogError::InvalidBuildingCategories(format!(
                "duplicate category ID {id}"
            )));
        }
    }
    Ok(categories)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GoalDefinition {
    pub id: i64,
    pub title: String,
    pub hint: String,
    pub description: String,
    /// Preserved source numeric reward; its gameplay type is not defined here.
    pub reward: i64,
}

fn parse_goals(value: Option<&Value>) -> Result<Vec<GoalDefinition>, CatalogError> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let entries = value.as_array().ok_or_else(|| {
        CatalogError::InvalidGoals("goals must be an array".to_owned())
    })?;
    let mut goals = Vec::with_capacity(entries.len());
    let mut seen = std::collections::BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let id = number(entry.get("id")).filter(|id| *id > 0)
            .ok_or_else(|| CatalogError::InvalidGoals(format!("goal {index} has an invalid ID")))?;
        if !seen.insert(id) {
            return Err(CatalogError::InvalidGoals(format!("duplicate goal ID {id}")));
        }
        let title = entry.get("title").and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| CatalogError::InvalidGoals(format!("goal {id} has no title")))?
            .to_owned();
        let reward = number(entry.get("reward"))
            .filter(|reward| *reward >= 0)
            .ok_or_else(|| CatalogError::InvalidGoals(format!("goal {id} has an invalid reward")))?;
        goals.push(GoalDefinition {
            id,
            title,
            hint: entry.get("hint").and_then(Value::as_str).unwrap_or_default().to_owned(),
            description: entry.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
            reward,
        });
    }
    Ok(goals)
}

fn parse_inventory_items(
    value: Option<&Value>,
) -> Result<BTreeMap<i64, InventoryItemDefinition>, CatalogError> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Ok(BTreeMap::new());
    };
    let mut items = BTreeMap::new();
    for (key, entry) in object {
        let id = number(entry.get("id"))
            .or_else(|| key.parse::<i64>().ok())
            .filter(|id| *id > 0)
            .ok_or_else(|| CatalogError::InvalidInventoryItems(format!(
                "inventory item key '{key}' has an invalid ID"
            )))?;
        if key.parse::<i64>().ok().is_some_and(|key_id| key_id != id) {
            return Err(CatalogError::InvalidInventoryItems(format!(
                "inventory item key '{key}' does not match its embedded ID"
            )));
        }
        let name = entry.get("name").and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| CatalogError::InvalidInventoryItems(format!(
                "inventory item {id} has no name"
            )))?
            .to_owned();
        let cash_price = number(entry.get("cashPrice")).unwrap_or(0);
        let drop_rate = number(entry.get("dropRate")).unwrap_or(0);
        let drops_from = number(entry.get("dropsFrom")).unwrap_or(0);
        if cash_price < 0 || drop_rate < 0 || drops_from < 0 {
            return Err(CatalogError::InvalidInventoryItems(format!(
                "inventory item {id} has a negative numeric field"
            )));
        }
        let droppable = number(entry.get("droppable")).unwrap_or(0) > 0;
        let item = InventoryItemDefinition {
            id,
            name,
            cash_price,
            droppable,
            drop_rate: u32::try_from(drop_rate).map_err(|_| {
                CatalogError::InvalidInventoryItems(format!(
                    "inventory item {id} has an invalid drop rate"
                ))
            })?,
            drops_from: u32::try_from(drops_from).map_err(|_| {
                CatalogError::InvalidInventoryItems(format!(
                    "inventory item {id} has an invalid drop source"
                ))
            })?,
            description: entry.get("description").and_then(Value::as_str)
                .unwrap_or_default().to_owned(),
        };
        if items.insert(id, item).is_some() {
            return Err(CatalogError::InvalidInventoryItems(format!(
                "duplicate inventory item ID {id}"
            )));
        }
    }
    Ok(items)
}

fn parse_storage_config(globals: Option<&Value>) -> Result<StorageConfig, CatalogError> {
    let Some(globals) = globals else { return Ok(StorageConfig::default()) };
    let has_storage_config = [
        "BASE_RESOURCE_LIMITS",
        "LIMIT_PER_LEVEL_SILO",
        "DEPOT_LIMITS",
    ].iter().any(|key| globals.get(*key).is_some());
    if !has_storage_config {
        return Ok(StorageConfig::default());
    }

    let invalid = |message: &str| {
        CatalogError::InvalidStorageConfig(message.to_owned())
    };
    let base = globals.get("BASE_RESOURCE_LIMITS")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("BASE_RESOURCE_LIMITS must be an object when storage config is supplied"))?;
    let required_limit = |key: &str| -> Result<i64, CatalogError> {
        number(base.get(key))
            .filter(|value| *value >= 0)
            .ok_or_else(|| invalid(&format!("BASE_RESOURCE_LIMITS.{key} must be a non-negative integer")))
    };
    let base_resource_limits = ResourceBundle {
        gold: required_limit("g")?,
        cash: match base.get("c") {
            None => 0,
            Some(value) => number(Some(value)).filter(|amount| *amount >= 0)
                .ok_or_else(|| invalid("BASE_RESOURCE_LIMITS.c must be a non-negative integer"))?,
        },
        wood: required_limit("w")?,
        oil: required_limit("o")?,
        steel: required_limit("s")?,
    };

    let limit_value = globals.get("LIMIT_PER_LEVEL_SILO")
        .and_then(|value| value.as_f64().or_else(|| value.as_str()?.parse::<f64>().ok()))
        .ok_or_else(|| invalid("LIMIT_PER_LEVEL_SILO must be a finite number"))?;
    if !limit_value.is_finite() || !(0.0..=1.0).contains(&limit_value) {
        return Err(invalid("LIMIT_PER_LEVEL_SILO must be between zero and one"));
    }

    let encoded = globals.get("DEPOT_LIMITS")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("DEPOT_LIMITS must be a JSON object encoded as a string"))?;
    let normalized = encoded.trim().strip_suffix(';').unwrap_or(encoded.trim());
    let parsed: Value = serde_json::from_str(normalized).map_err(|error| {
        invalid(&format!("invalid DEPOT_LIMITS JSON: {error}"))
    })?;
    let object = parsed.as_object()
        .ok_or_else(|| invalid("DEPOT_LIMITS must decode to an object"))?;
    let allowed_resources = ["g", "o", "w", "s"];
    let mut depot_limits = BTreeMap::new();
    for resource in object.keys() {
        if !allowed_resources.contains(&resource.as_str()) {
            return Err(invalid(&format!("DEPOT_LIMITS contains unknown resource code '{resource}'")));
        }
    }
    for resource in allowed_resources {
        let values = object.get(resource)
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(&format!("DEPOT_LIMITS entry '{resource}' must be an array")))?;
        if values.is_empty() {
            return Err(invalid(&format!("DEPOT_LIMITS entry '{resource}' cannot be empty")));
        }
        let mut ids = Vec::with_capacity(values.len());
        for value in values {
            let id = number(Some(value)).filter(|value| *value > 0)
                .ok_or_else(|| invalid(&format!(
                    "DEPOT_LIMITS entry '{resource}' contains an invalid building ID"
                )))?;
            if ids.contains(&id) {
                return Err(invalid(&format!(
                    "DEPOT_LIMITS entry '{resource}' contains duplicate building ID {id}"
                )));
            }
            ids.push(id);
        }
        depot_limits.insert(resource.to_owned(), ids);
    }

    Ok(StorageConfig {
        base_resource_limits,
        limit_per_level_silo: limit_value,
        depot_limits,
    })
}

fn parse_production_config(globals: Option<&Value>) -> Result<ProductionConfig, CatalogError> {
    let Some(globals) = globals else { return Ok(ProductionConfig::default()) };
    let durations = globals.get("COLLECT_MINUTES").and_then(Value::as_array);
    let multipliers = globals.get("COLLECT_MULTIPLIER").and_then(Value::as_array);
    match (durations, multipliers) {
        (None, None) => return Ok(ProductionConfig::default()),
        (Some(_), None) | (None, Some(_)) => {
            return Err(CatalogError::InvalidProductionConfig(
                "COLLECT_MINUTES and COLLECT_MULTIPLIER must be supplied together".to_owned()
            ));
        }
        _ => {}
    }
    let durations = durations.expect("paired source duration array");
    let multipliers = multipliers.expect("paired source multiplier array");
    if durations.is_empty() || durations.len() != multipliers.len() {
        return Err(CatalogError::InvalidProductionConfig(
            "worker duration and multiplier arrays must have the same non-zero length".to_owned()
        ));
    }
    let mut options = Vec::with_capacity(durations.len());
    for (index, (minutes_value, multiplier_value)) in
        durations.iter().zip(multipliers.iter()).enumerate()
    {
        let minutes = number(Some(minutes_value))
            .and_then(|value| u64::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MINUTES entry {index} must be a positive integer"
            )))?;
        let multiplier = multiplier_value.as_f64()
            .or_else(|| multiplier_value.as_str()?.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            .ok_or_else(|| CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MULTIPLIER entry {index} must be a positive finite number"
            )))?;
        let scaled = multiplier * 1_000.0;
        let rounded = scaled.round();
        if !scaled.is_finite() || (scaled - rounded).abs() > 1e-7 {
            return Err(CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MULTIPLIER entry {index} cannot be represented exactly in thousandths"
            )));
        }
        if rounded > u32::MAX as f64 {
            return Err(CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MULTIPLIER entry {index} is too large"
            )));
        }
        let duration_seconds = minutes.checked_mul(60).ok_or_else(|| {
            CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MINUTES entry {index} overflows seconds"
            ))
        })?;
        if options.iter().any(|option: &ProductionOption| option.duration_seconds == duration_seconds) {
            return Err(CatalogError::InvalidProductionConfig(format!(
                "COLLECT_MINUTES entry {index} duplicates an existing worker shift duration"
            )));
        }
        options.push(ProductionOption {
            duration_seconds,
            multiplier_milli: rounded as u32,
        });
    }
    Ok(ProductionConfig { options })
}

fn parse_upgrade_target(value: Option<&Value>, index: usize) -> Result<Option<i64>, CatalogError> {
    let Some(value) = value else { return Ok(None) };
    let Some(target_id) = number(Some(value)) else {
        if value.is_null() {
            return Ok(None);
        }
        return Err(CatalogError::InvalidUpgrade {
            index, reason: "upgrades_to must be a numeric catalogue ID".to_owned(),
        });
    };
    match target_id {
        -1 | 0 => Ok(None),
        id if id > 0 => Ok(Some(id)),
        _ => Err(CatalogError::InvalidUpgrade {
            index, reason: "upgrade target IDs must be positive".to_owned(),
        }),
    }
}

fn parse_inventory_requirements(
    value: Option<&Value>,
    index: usize,
) -> Result<BTreeMap<i64, u32>, CatalogError> {
    let Some(value) = value else { return Ok(BTreeMap::new()) };
    let Some(encoded) = value.as_str() else {
        if value.is_null() { return Ok(BTreeMap::new()) }
        return Err(CatalogError::InvalidUpgrade {
            index, reason: "inventory_ids must be a JSON object string".to_owned(),
        });
    };
    if encoded.trim().is_empty() || encoded.trim() == "null" {
        return Ok(BTreeMap::new());
    }
    let parsed: Value = serde_json::from_str(encoded).map_err(|error| {
        CatalogError::InvalidUpgrade {
            index, reason: format!("invalid inventory_ids JSON: {error}"),
        }
    })?;
    if parsed.is_null() {
        return Ok(BTreeMap::new());
    }
    let object = parsed.as_object().ok_or_else(|| CatalogError::InvalidUpgrade {
        index, reason: "inventory_ids must decode to an object".to_owned(),
    })?;
    let mut requirements = BTreeMap::new();
    for (raw_id, raw_quantity) in object {
        let item_id = raw_id.parse::<i64>().ok().filter(|id| *id > 0)
            .ok_or_else(|| CatalogError::InvalidUpgrade {
                index, reason: format!("invalid inventory item ID '{raw_id}'"),
            })?;
        let quantity = raw_quantity.as_u64()
            .or_else(|| raw_quantity.as_str().and_then(|value| value.parse::<u64>().ok()))
            .and_then(|value| u32::try_from(value).ok())
            .filter(|quantity| *quantity > 0)
            .ok_or_else(|| CatalogError::InvalidUpgrade {
                index, reason: format!("invalid inventory quantity for item {item_id}"),
            })?;
        if requirements.insert(item_id, quantity).is_some() {
            return Err(CatalogError::InvalidUpgrade {
                index, reason: format!("duplicate inventory item ID {item_id}"),
            });
        }
    }
    Ok(requirements)
}

fn parse_levels(value: Option<&Value>) -> Result<Vec<LevelDefinition>, CatalogError> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let entries = value.as_array().ok_or_else(|| {
        CatalogError::InvalidLevels("levels must be an array".to_owned())
    })?;
    let mut levels = Vec::with_capacity(entries.len());
    let mut previous_experience = None;

    for (index, entry) in entries.iter().enumerate() {
        let number = u16::try_from(index + 1).map_err(|_| {
            CatalogError::InvalidLevels("level count exceeds the supported range".to_owned())
        })?;
        let name = entry.get("name").and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| CatalogError::InvalidLevels(format!("level {number} has no name")))?
            .to_owned();
        let experience_required = number_value(entry.get("exp_required"))
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| CatalogError::InvalidLevels(format!(
                "level {number} has an invalid experience threshold"
            )))?;
        if previous_experience.is_some_and(|previous| experience_required < previous) {
            return Err(CatalogError::InvalidLevels(format!(
                "level {number} has a decreasing experience threshold"
            )));
        }
        previous_experience = Some(experience_required);

        let reward_amount = number_value(entry.get("reward_amount")).unwrap_or(0);
        if reward_amount < 0 {
            return Err(CatalogError::InvalidLevels(format!(
                "level {number} has a negative reward"
            )));
        }
        let reward_resource = if reward_amount == 0 {
            None
        } else {
            let code = entry.get("reward_type").and_then(Value::as_str).unwrap_or_default();
            Some(ResourceKind::from_catalog_code(code).ok_or_else(|| {
                CatalogError::InvalidLevels(format!(
                    "level {number} has unsupported reward type '{code}'"
                ))
            })?)
        };
        levels.push(LevelDefinition {
            number,
            name,
            experience_required,
            reward_resource,
            reward_amount,
        });
    }

    Ok(levels)
}

fn number_value(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_str()?.parse::<i64>().ok())
}

fn number(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_str()?.parse::<i64>().ok())
}

fn positive_u16(value: Option<&Value>) -> Option<u16> {
    number(value).and_then(|value| u16::try_from(value).ok()).filter(|value| *value > 0)
}

fn parse_cost(value: Option<&Value>, index: usize) -> Result<ResourceBundle, CatalogError> {
    let encoded = value.and_then(Value::as_str).ok_or(CatalogError::MissingField {
        index, field: "costs",
    })?;
    let costs: Value = serde_json::from_str(encoded)
        .map_err(|error| CatalogError::InvalidCost { index, reason: error.to_string() })?;
    let get = |key: &str| -> Result<i64, CatalogError> {
        match costs.get(key) {
            None => Ok(0),
            Some(value) => value.as_i64().or_else(|| value.as_str().and_then(|v| v.parse().ok()))
                .filter(|amount| *amount >= 0)
                .ok_or_else(|| CatalogError::InvalidCost {
                    index, reason: format!("invalid non-negative cost for {key}"),
                }),
        }
    };
    Ok(ResourceBundle {
        wood: get("w")?,
        gold: get("g")?,
        steel: get("s")?,
        oil: get("o")?,
        cash: get("c")?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    InvalidJson(String),
    InvalidPatch(String),
    MissingItems,
    MissingField { index: usize, field: &'static str },
    InvalidCost { index: usize, reason: String },
    InvalidCollect { index: usize, reason: String },
    InvalidExperience { index: usize, reason: String },
    InvalidTraining { index: usize, reason: String },
    InvalidMinimumLevel { index: usize, reason: String },
    InvalidBuildTime { index: usize, reason: String },
    InvalidUpgrade { index: usize, reason: String },
    InvalidProperties { index: usize, reason: String },
    InvalidStorageConfig(String),
    InvalidProductionConfig(String),
    InvalidInventoryItems(String),
    InvalidBuildingCategories(String),
    UnknownInventoryItem { building_id: i64, item_id: i64 },
    UnknownUpgradeTarget { building_id: i64, target_id: i64 },
    UnknownTrainingUnit { building_id: i64, unit_id: i64 },
    InvalidLevels(String),
    InvalidGoals(String),
    DuplicateId { id: i64, kind: &'static str },
    NoUsableDefinitions,
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CatalogError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_preserved_goal_presentation_without_inventing_trigger_rules() {
        let catalog = NativeCatalog::preserved_154().unwrap();
        assert_eq!(catalog.goals.len(), 91);
        let first = catalog.goals.iter().find(|goal| goal.id == 2).unwrap();
        assert_eq!(first.title, "Train another Villager");
        assert_eq!(first.reward, 10);
        assert!(first.description.contains("train villager"));
    }

    #[test]
    fn imports_original_building_and_unit_records() {
        let source = r#"{
          "items": [
            {"id":"1","type":"b","name":"House I","width":"2","height":"3","life":"180",
             "img_name":"0001_house_1_m","costs":"{\"w\":30,\"c\":2}"},
            {"id":"1002","type":"u","name":"Red Tank","life":"150","attack":"18",
             "attack_range":"8","velocity":"6","img_name":"1002_Red_Tank_m",
             "costs":"{\"g\":300,\"o\":600}"},
            {"id":"7","type":"l","name":"Level data"}
          ]
        }"#;
        let catalog = NativeCatalog::from_json(source).unwrap();
        assert_eq!(catalog.buildings.len(), 1);
        assert_eq!(catalog.units.len(), 1);
        let house = catalog.buildings.get(&1).unwrap();
        assert_eq!((house.width, house.height, house.max_health), (2, 3, 180));
        assert_eq!(house.cost.wood, 30);
        assert_eq!(house.cost.cash, 2);
        assert_eq!(house.experience_reward, 0);
        let tank = catalog.units.get(&1002).unwrap();
        assert_eq!((tank.damage, tank.attack_range, tank.move_per_tick), (18, 8, 6));
        assert_eq!(tank.cost.gold, 300);
        assert_eq!(tank.cost.oil, 600);
        assert_eq!(tank.experience_reward, 0);
    }


    #[test]
    fn imports_original_building_collection_rules() {
        let catalog = NativeCatalog::preserved_154().unwrap();
        let house = catalog.buildings.get(&1).unwrap();
        assert_eq!(house.experience_reward, 3);
        assert_eq!(catalog.buildings.get(&26).unwrap().trains_unit_ids, vec![1001]);
        assert_eq!(catalog.buildings.get(&26).unwrap().min_level, 1);
        assert_eq!(catalog.buildings.get(&30).unwrap().trains_unit_ids, vec![1007]);
        assert_eq!(catalog.buildings.get(&40).unwrap().min_level, 5);
        assert_eq!(catalog.buildings.get(&2).unwrap().build_time_seconds, 5);
        assert_eq!(catalog.buildings.get(&2).unwrap().upgrade_to, Some(6));
        assert_eq!(catalog.buildings.get(&6).unwrap().upgrade_inventory_requirements,
            [(2, 1), (17, 2)].into_iter().collect());
        assert_eq!(catalog.buildings.get(&4).unwrap().upgrade_to, Some(8));
        assert_eq!(catalog.buildings.get(&8).unwrap().upgrade_inventory_requirements,
            [(14, 2), (21, 1), (37, 1)].into_iter().collect());
        assert_eq!(catalog.buildings.get(&18).unwrap().upgrade_to, Some(90));
        assert_eq!(catalog.buildings.get(&90).unwrap().upgrade_inventory_requirements,
            [(1, 2), (16, 1), (38, 1)].into_iter().collect());
        assert!(catalog.buildings.get(&932).unwrap().is_silo);
        assert!(catalog.buildings.get(&108).unwrap().is_farm);
        assert!(catalog.buildings.get(&109).unwrap().is_farm);
        assert!(!catalog.buildings.get(&2).unwrap().is_farm);
        assert!(catalog.buildings.get(&92).unwrap().is_decoration);
        assert!(!catalog.buildings.get(&2).unwrap().is_decoration);
        assert!(catalog.buildings.get(&176).unwrap().is_wonder);
        assert_eq!(catalog.buildings.get(&932).unwrap().population, 20_000);
        assert_eq!(catalog.buildings.get(&941).unwrap().population, 25_000);
        assert_eq!(catalog.buildings.get(&942).unwrap().population, 30_000);
        assert_eq!(catalog.inventory_items.len(), 90);
        assert_eq!(catalog.inventory_items.get(&1).unwrap().name, "Cement");
        assert_eq!(catalog.inventory_items.get(&2).unwrap().name, "Wood");
        assert_eq!(catalog.inventory_items.get(&17).unwrap().name, "Plank");
                assert!(catalog.buildings.get(&2).unwrap().is_depot);
        assert_eq!(catalog.storage.base_resource_limits.wood, 20_000);
        assert_eq!(catalog.storage.limit_per_level_silo, 0.2);
        assert_eq!(catalog.storage.depot_limits["w"], vec![1, 5, 15, 25]);
        assert_eq!(catalog.buildings.get(&6).unwrap().build_time_seconds, 1800);
        assert_eq!(catalog.start_max_population, 20);
        assert_eq!(catalog.max_population_cap, 175);
        assert_eq!(catalog.max_population_per_level, 3);
        assert_eq!(catalog.building_categories.get(&1).unwrap().name, "Village");
        assert_eq!(catalog.building_categories.get(&1).unwrap().subcategories[&11], "Houses");
        assert_eq!(catalog.building_categories.get(&2).unwrap().subcategories[&21], "Turrets");
                assert!(catalog.buildings.get(&1).unwrap().in_store);
        assert_eq!(catalog.buildings.get(&1).unwrap().category_id, 1);
        assert_eq!(catalog.buildings.get(&1).unwrap().subcategory_id, 11);
        assert_eq!(catalog.buildings.get(&1).unwrap().display_order, 10);
        assert!(!catalog.buildings.get(&26).unwrap().in_store);
        assert_eq!(catalog.buildings.get(&1).unwrap().population, 3);
        assert!(catalog.buildings.get(&1).unwrap().grants_population);
        assert!(catalog.buildings.get(&175).unwrap().raises_population_cap);
        assert!(!catalog.buildings.get(&932).unwrap().grants_population);
        assert_eq!(catalog.units.get(&1001).unwrap().population, 1);
        assert_eq!(catalog.units.get(&1010).unwrap().population, 3);
        let worker = catalog.units.get(&1001).unwrap();
        assert!(worker.is_worker);
        assert!(worker.is_harvester);
        assert_eq!(catalog.production.options.len(), 4);
        assert_eq!(
            catalog.production.options.iter().map(|option| option.duration_seconds).collect::<Vec<_>>(),
            vec![300, 3_600, 14_400, 28_800]
        );
        assert_eq!(
            catalog.production.options.iter().map(|option| option.multiplier_milli).collect::<Vec<_>>(),
            vec![250, 1_000, 2_000, 3_000]
        );
        let soldier = catalog.units.get(&1007).unwrap();
        assert!(!soldier.is_worker);
        assert!(!catalog.units.get(&1187).unwrap().is_armored);
        assert!(!catalog.units.get(&1260).unwrap().is_armored);
        assert!(catalog.units.get(&1207).unwrap().is_armored);
        assert_eq!(soldier.experience_reward, 3);
        assert_eq!(soldier.min_level, 1);
        assert_eq!(catalog.units.get(&1027).unwrap().min_level, 4);
        let wood_factory = catalog.buildings.get(&2).unwrap();
        assert_eq!(wood_factory.experience_reward, 5);
        assert!(wood_factory.trains_unit_ids.is_empty());
        assert_eq!(wood_factory.collect_amount, 150);
        assert_eq!(wood_factory.collect_resource, Some(ResourceKind::Wood));
        assert_eq!(wood_factory.max_collects, 0);
        assert_eq!(wood_factory.activation_seconds, 1);
        assert_eq!(wood_factory.collect_experience, 7);

        let stoneage = catalog.buildings.get(&66).unwrap();
        assert_eq!(stoneage.collect_amount, 1800);
        assert_eq!(stoneage.collect_resource, Some(ResourceKind::Steel));
        assert_eq!(stoneage.max_collects, 25);
        assert_eq!(stoneage.activation_seconds, 21_600);
        assert_eq!(stoneage.collect_experience, 20);

        let cash_wonder = catalog.buildings.get(&176).unwrap();
        assert_eq!(cash_wonder.collect_amount, 1);
        assert_eq!(cash_wonder.collect_resource, Some(ResourceKind::Cash));
        assert_eq!(cash_wonder.max_collects, 100);
        assert_eq!(cash_wonder.activation_seconds, 86_400);

        let grape_field = catalog.buildings.get(&108).unwrap();
        assert_eq!(grape_field.collect_amount, 100);
        assert_eq!(grape_field.collect_resource, Some(ResourceKind::Gold));
        assert_eq!(grape_field.activation_seconds, 3_600);
        assert_eq!(grape_field.collect_experience, 2);

        let house = catalog.buildings.get(&1).unwrap();
        assert_eq!(house.collect_amount, 0);
        assert_eq!(house.collect_resource, None);
    }

    #[test]
    fn imports_the_preserved_base_catalogue() {
        let source = include_str!("../../../config/main.json");
        let catalog = NativeCatalog::from_json(source).expect("base Social Wars catalogue imports");
        assert_eq!(catalog.buildings.len(), 469);
        assert_eq!(catalog.units.len(), 308);
        assert_eq!(catalog.buildings.get(&1).unwrap().sprite_key, "sprites/0001_house_1_m.swf");
        assert_eq!(catalog.units.get(&1002).unwrap().name, "Red Tank");
    }


    #[test]
    fn imports_catalogue_with_all_preservation_patches_in_order() {
        let source = include_str!("../../../config/main.json");
        let patches = [
            include_str!("../../../config/patch/atom_fusion_item.json"),
            include_str!("../../../config/patch/unit_patch.json"),
            include_str!("../../../config/patch/atom_fusion_items_data.json"),
            include_str!("../../../config/patch/atom_fusion_powerup.json"),
            include_str!("../../../config/patch/targets.json"),
        ];
        let catalog = NativeCatalog::from_json_with_patches(source, &patches)
            .expect("patched Social Wars catalogue imports");
        assert_eq!(catalog.buildings.len(), 470);
        assert_eq!(catalog.units.len(), 429);
        assert_eq!(catalog.buildings.get(&302).unwrap().name, "Atom Fusion");
        assert_eq!(catalog.units.get(&1307).unwrap().name, "Glaivestorm Mech");
    }

    #[test]
    fn loads_the_embedded_preserved_catalogue_for_runtime_sessions() {
        let catalog = NativeCatalog::preserved_154().unwrap();
        assert_eq!(catalog.buildings.len(), 470);
        assert_eq!(catalog.units.len(), 429);
        assert_eq!(catalog.levels.len(), 100);
        assert_eq!(catalog.levels[0].name, "Slave");
        assert_eq!(catalog.levels[1].experience_required, 40);
        assert_eq!(catalog.levels[1].reward_resource, Some(ResourceKind::Wood));
        assert_eq!(catalog.levels[1].reward_amount, 250);
        assert_eq!(
            catalog.buildings.values().filter(|building| building.upgrade_to.is_some()).count(),
            56
        );
    }

    #[test]
    fn rejects_unsafe_sprite_paths() {
        let source = r#"{"items":[
          {"id":"1","type":"b","name":"House","width":"1","height":"1","life":"10",
           "img_name":"../outside","costs":"{}"},
          {"id":"2","type":"u","name":"Unit","life":"10","img_name":"unit",
           "costs":"{}"}
        ]}"#;
        assert!(matches!(
            NativeCatalog::from_json(source),
            Err(CatalogError::MissingField { field: "img_name", .. })
        ));
    }
}


fn apply_patch(document: &mut Value, patch: &Value) -> Result<(), String> {
    let operations = patch.as_array().ok_or("JSON Patch must be an array")?;
    for operation in operations {
        let op = operation.get("op").and_then(Value::as_str).ok_or("missing patch op")?;
        let path = operation.get("path").and_then(Value::as_str).ok_or("missing patch path")?;
        let parts = parse_pointer(path)?;
        let (parent, key) = pointer_parent_mut(document, &parts)?;
        match op {
            "add" => {
                let value = operation.get("value").cloned().ok_or("missing patch value")?;
                match parent {
                    Value::Object(object) => { object.insert(key, value); }
                    Value::Array(items) if key == "-" => items.push(value),
                    Value::Array(items) => {
                        let index = key.parse::<usize>().map_err(|_| "invalid array index")?;
                        if index > items.len() { return Err("array insertion index out of range".to_owned()); }
                        items.insert(index, value);
                    }
                    _ => return Err("patch parent is not a container".to_owned()),
                }
            }
            "replace" => {
                let value = operation.get("value").cloned().ok_or("missing patch value")?;
                match parent {
                    Value::Object(object) => {
                        let target = object.get_mut(&key).ok_or("replace key not found")?;
                        *target = value;
                    }
                    Value::Array(items) => {
                        let index = key.parse::<usize>().map_err(|_| "invalid array index")?;
                        let target = items.get_mut(index).ok_or("replace index out of range")?;
                        *target = value;
                    }
                    _ => return Err("patch parent is not a container".to_owned()),
                }
            }
            "remove" => match parent {
                Value::Object(object) => { object.remove(&key).ok_or("remove key not found")?; }
                Value::Array(items) => {
                    let index = key.parse::<usize>().map_err(|_| "invalid array index")?;
                    if index >= items.len() { return Err("remove index out of range".to_owned()); }
                    items.remove(index);
                }
                _ => return Err("patch parent is not a container".to_owned()),
            },
            _ => return Err(format!("unsupported patch operation: {op}")),
        }
    }
    Ok(())
}

fn parse_pointer(pointer: &str) -> Result<Vec<String>, String> {
    if !pointer.starts_with('/') { return Err("JSON Pointer must begin with '/'".to_owned()); }
    pointer.split('/').skip(1).map(|part| {
        let mut decoded = String::new();
        let mut chars = part.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                match chars.next() {
                    Some('0') => decoded.push('~'),
                    Some('1') => decoded.push('/'),
                    _ => return Err("invalid JSON Pointer escape".to_owned()),
                }
            } else {
                decoded.push(ch);
            }
        }
        Ok(decoded)
    }).collect()
}

fn pointer_parent_mut<'a>(document: &'a mut Value, parts: &[String]) -> Result<(&'a mut Value, String), String> {
    let (key, parents) = parts.split_last().ok_or("root patch is unsupported")?;
    let mut current = document;
    for part in parents {
        current = match current {
            Value::Object(object) => object.get_mut(part).ok_or("JSON Pointer object key not found")?,
            Value::Array(items) => {
                let index = part.parse::<usize>().map_err(|_| "invalid JSON Pointer array index")?;
                items.get_mut(index).ok_or("JSON Pointer array index out of range")?
            }
            _ => return Err("JSON Pointer traversed a non-container".to_owned()),
        };
    }
    Ok((current, key.clone()))
}
