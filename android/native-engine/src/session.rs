//! High-level native gameplay session shared by the C ABI and Android host.

use crate::{
    advance_simulation_tick_full, build_render_scene_with_research, CatalogError, CombatEvent,
    CollectionResult, EngineError, GridPoint, NativeCatalog, ResourceBundle, ResourceKind,
    RenderItem, SaveError, TrainingQueueItem, UnitDomain, World, PLAYER_ENEMY, PLAYER_SELF,
    WorkerProductionJob, WorkerProductionResult,
};
use crate::catalog::LevelDefinition;
use crate::campaign::{self, ActiveCampaignState, CampaignBattleOutcome};
use crate::legacy_import::{
    self, CommandEnvelope, CommandReceipt, LegacyImportReport, VerifiedCommandKind,
};
use crate::research::{
    self, ACADEMY_DEFINITION_ID, COMMAND_CENTER_DEFINITION_ID, RESEARCH_LAB_DEFINITION_ID,
    ResearchBonusSummary, ResearchJob,
};
use serde::Serialize;

const MAX_PATH_EXPANSIONS_PER_TICK: usize = 4096;

pub struct NativeSession {
    world: World,
    catalog: NativeCatalog,
    last_combat_events: Vec<CombatEvent>,
    offline_elapsed_seconds: u64,
    offline_completed_constructions: u32,
    offline_completed_training: u32,
    offline_completed_research: Option<String>,
}

#[derive(Serialize)]
struct ConstructionStatus {
    instance_id: u64,
    remaining_seconds: u64,
    total_seconds: u64,
}

#[derive(Serialize)]
struct SiloStatus {
    instance_id: u64,
    definition_id: i64,
    population_value: u64,
    required_level: u16,
}

#[derive(Serialize)]
struct CollectionStatus {
    instance_id: u64,
    resource: crate::ResourceKind,
    amount: i64,
    remaining_seconds: u64,
    remaining_collections: Option<u32>,
    ready: bool,
}

#[derive(Serialize)]
struct WorkerStatus {
    instance_id: u64,
    definition_id: i64,
    owner: u8,
    is_harvester: bool,
    assigned: bool,
}

#[derive(Serialize)]
struct WorkerJobStatus {
    worker_instance_id: u64,
    building_instance_id: u64,
    resource: crate::ResourceKind,
    amount: i64,
    multiplier_milli: u32,
    started_at: u64,
    completes_at: u64,
    remaining_seconds: u64,
    ready: bool,
}

#[derive(Serialize)]
struct PopulationSnapshot {
    used: u64,
    base_allowance: u64,
    housing_capacity: u64,
    raised_cap_bonus: u64,
    per_level_allowance: u64,
    maximum_cap: u64,
    estimated_capacity: u64,
    estimated_available: u64,
}

#[derive(Serialize)]
struct BuildingCatalogEntry<'a> {
    id: i64,
    name: &'a str,
    min_level: u16,
    in_store: bool,
    category_id: u16,
    category_name: &'a str,
    subcategory_id: u16,
    subcategory_name: &'a str,
    display_order: i32,
    width: u16,
    height: u16,
    cost: crate::ResourceBundle,
    sprite_key: &'a str,
    attack_damage: u32,
    attack_range: u16,
}

#[derive(Serialize)]
struct UnitCatalogEntry<'a> {
    id: i64,
    name: &'a str,
    min_level: u16,
    population: u32,
    damage: u32,
    attack_range: u16,
    move_per_tick: u16,
    cost: crate::ResourceBundle,
    sprite_key: &'a str,
    domain: u8,
}

#[derive(Serialize)]
struct InventoryCatalogEntry<'a> {
    id: i64,
    name: &'a str,
    cash_price: i64,
    droppable: bool,
    drop_rate: u32,
    drops_from: u32,
    description: &'a str,
}

#[derive(Serialize)]
struct GoalCatalogEntry<'a> {
    id: i64,
    title: &'a str,
    hint: &'a str,
    description: &'a str,
    reward: i64,
}

#[derive(Serialize)]
struct NativeCatalogSnapshot<'a> {
    schema_version: u32,
    buildings: Vec<BuildingCatalogEntry<'a>>,
    units: Vec<UnitCatalogEntry<'a>>,
    inventory_items: Vec<InventoryCatalogEntry<'a>>,
    goals: Vec<GoalCatalogEntry<'a>>,
}

#[derive(Serialize)]
struct StorageSnapshot<'a> {
    base_resource_limits: crate::ResourceBundle,
    limit_per_level_silo: f64,
    depot_limits: &'a std::collections::BTreeMap<String, Vec<i64>>,
    placed_silos: &'a [SiloStatus],
    effective_limits: crate::ResourceBundle,
    caps_active: bool,
}

#[derive(Serialize)]
struct TrainingQueueEntry {
    queue_id: u64,
    definition_id: i64,
    name: String,
    spawn_position: GridPoint,
    remaining_seconds: u64,
    total_seconds: u64,
}

#[derive(Serialize)]
struct ResearchTechStatus {
    id: String,
    name: String,
    description: String,
    min_level: u16,
    requires_dedicated_lab: bool,
    prerequisite_ids: Vec<String>,
    duration_seconds: u64,
    cost: ResourceBundle,
    required_inventory: std::collections::BTreeMap<i64, u32>,
    experience_reward: u64,
    collection_bonus_pct: u32,
    completed: bool,
    active: bool,
    remaining_seconds: u64,
    unlocked: bool,
    can_afford: bool,
}

#[derive(Serialize)]
struct ResearchSnapshot {
    bonuses: ResearchBonusSummary,
    has_dedicated_lab: bool,
    active_tech_id: Option<String>,
    active_remaining_seconds: u64,
    techs: Vec<ResearchTechStatus>,
}

#[derive(Serialize)]
struct CampaignStageStatus {
    id: u32,
    title: String,
    description: String,
    min_level: u16,
    prerequisite_stage_id: Option<u32>,
    unlocked: bool,
    completed: bool,
    reward_claimed: bool,
    reward_resources: ResourceBundle,
    reward_experience: u64,
    map_width: u16,
    map_height: u16,
    enemy_building_count: usize,
    enemy_unit_count: usize,
}

#[derive(Serialize)]
struct ActiveCampaignSnapshot {
    stage_id: u32,
    title: String,
    outcome: &'static str,
    enemy_buildings_left: usize,
    enemy_units_left: usize,
    player_units_left: usize,
}

#[derive(Serialize)]
struct GoalStatus {
    id: i64,
    title: String,
    hint: String,
    description: String,
    reward: i64,
    claimed: bool,
    progress: u64,
    target: u64,
    completed: bool,
}

#[derive(Serialize)]
struct OfflineSummarySnapshot {
    elapsed_seconds: u64,
    completed_constructions: u32,
    completed_training: u32,
    completed_research: Option<String>,
}

#[derive(Serialize)]
struct QuestStatisticsSnapshot {
    lifetime_collected_resources: ResourceBundle,
    lifetime_collection_events: ResourceBundle,
    lifetime_units_trained: u64,
    lifetime_expansions_bought: u64,
    lifetime_group_move_orders: u64,
    lifetime_trees_harvested: u64,
    enemy_buildings_destroyed: u64,
    enemy_units_defeated: u64,
    trolls_defeated: u64,
}

#[derive(Serialize)]
struct UpgradeOption<'a> {
    source_instance_id: u64,
    source_definition_id: i64,
    target_definition_id: i64,
    target_name: &'a str,
    target_min_level: u16,
    target_build_time_seconds: u64,
    target_cost: crate::ResourceBundle,
    required_inventory_items: &'a std::collections::BTreeMap<i64, u32>,
    unlocked: bool,
    can_afford: bool,
    has_required_inventory: bool,
    worker_assigned_to_source: bool,
}

#[derive(Serialize)]
struct SessionSnapshot<'a> {
    schema_version: u32,
    command_seq: u64,
    empire_name: &'a str,
    tick: u64,
    width: u16,
    height: u16,
    resources: ResourceBundle,
    experience: u64,
    level: u16,
    level_name: &'a str,
    experience_to_next_level: Option<u64>,
    available_training_units: &'a [i64],
    unlocked_buildings: &'a [i64],
    constructing_buildings: &'a [ConstructionStatus],
    collection_status: &'a [CollectionStatus],
    worker_instances: &'a [WorkerStatus],
    worker_production_jobs: &'a [WorkerJobStatus],
    production_options: &'a [crate::catalog::ProductionOption],
    inventory: &'a std::collections::BTreeMap<i64, u32>,
    inventory_item_names: &'a std::collections::BTreeMap<i64, &'a str>,
    population: PopulationSnapshot,
    upgrade_options: &'a [UpgradeOption<'a>],
    storage: StorageSnapshot<'a>,
    training_queue: Vec<TrainingQueueEntry>,
    research: ResearchSnapshot,
    campaigns: Vec<CampaignStageStatus>,
    active_campaign: Option<ActiveCampaignSnapshot>,
    goals: Vec<GoalStatus>,
    quest_statistics: QuestStatisticsSnapshot,
    offline_summary: OfflineSummarySnapshot,
    world_checksum: String,
    items: &'a [RenderItem],
    combat_events: &'a [CombatEvent],
}

impl NativeSession {
    pub fn new(
        width: u16,
        height: u16,
        resources: ResourceBundle,
    ) -> Result<Self, SessionError> {
        let catalog = NativeCatalog::preserved_154().map_err(SessionError::Catalog)?;
        let mut world = World::new(width, height, resources).map_err(SessionError::Engine)?;
        let base = &catalog.storage.base_resource_limits;
        world.storage_caps_active = resources.gold <= base.gold
            && resources.wood <= base.wood
            && resources.oil <= base.oil
            && resources.steel <= base.steel;
        Ok(Self {
            world,
            catalog,
            last_combat_events: Vec::new(),
            offline_elapsed_seconds: 0,
            offline_completed_constructions: 0,
            offline_completed_training: 0,
            offline_completed_research: None,
        })
    }

    pub fn from_save(save_json: &str) -> Result<Self, SessionError> {
        let catalog = NativeCatalog::preserved_154().map_err(SessionError::Catalog)?;
        let mut world = crate::decode_save(save_json).map_err(SessionError::Save)?;
        // Older saves did not persist a level. Derive it from cumulative XP without
        // replaying historical rewards, which could duplicate resources.
        if world.level == 0 {
            world.level = catalog.levels.iter()
                .take_while(|level| level.experience_required <= world.experience)
                .last()
                .map(|level| level.number)
                .unwrap_or(1);
        } else if !catalog.levels.is_empty()
            && world.level as usize > catalog.levels.len()
        {
            return Err(SessionError::InvalidLevelState(world.level));
        }
        validate_worker_production_state(&world, &catalog)?;
        validate_inventory_state(&world, &catalog)?;
        let now_unix_seconds = current_unix_seconds();
        let offline_elapsed_seconds = if world.last_active_unix_seconds > 0
            && now_unix_seconds > world.last_active_unix_seconds
        {
            now_unix_seconds - world.last_active_unix_seconds
        } else {
            0
        };
        let due_constructions = if now_unix_seconds > 0 {
            world.buildings.values()
                .filter(|b| b.construction_xp_pending && b.construction_complete_at > 0 && b.construction_complete_at <= now_unix_seconds)
                .count() as u32
        } else {
            0
        };
        let due_training = if now_unix_seconds > 0 && world.active_campaign.is_none() {
            world.training_queue.iter()
                .filter(|item| item.completes_at <= now_unix_seconds)
                .count() as u32
        } else {
            0
        };
        let due_research = if now_unix_seconds > 0 {
            world.active_research.as_ref()
                .filter(|job| job.completes_at <= now_unix_seconds)
                .map(|job| job.tech_id.clone())
        } else {
            None
        };
        let mut session = Self {
            world,
            catalog,
            last_combat_events: Vec::new(),
            offline_elapsed_seconds,
            offline_completed_constructions: due_constructions,
            offline_completed_training: due_training,
            offline_completed_research: due_research,
        };
        // Settle construction, research, and training timers that elapsed while the game was closed.
        if now_unix_seconds > 0 {
            session.complete_due_timers(now_unix_seconds)?;
            session.world.last_active_unix_seconds = now_unix_seconds;
        }
        Ok(session)
    }

    /// Import an original Flash/offline-core JSON village save into a validated NativeSession.
    pub fn import_legacy_save(
        raw_json: &str,
    ) -> Result<(Self, LegacyImportReport), SessionError> {
        let catalog = NativeCatalog::preserved_154().map_err(SessionError::Catalog)?;
        let (mut world, report) = legacy_import::import_legacy_save_to_world(raw_json, &catalog)
            .map_err(SessionError::LegacyImport)?;
        let limits = calculate_effective_storage_limits(&world, &catalog);
        world.storage_caps_active = world.resources.gold <= limits.gold
            && world.resources.wood <= limits.wood
            && world.resources.oil <= limits.oil
            && world.resources.steel <= limits.steel;
        let session = Self {
            world,
            catalog,
            last_combat_events: Vec::new(),
            offline_elapsed_seconds: 0,
            offline_completed_constructions: 0,
            offline_completed_training: 0,
            offline_completed_research: None,
        };
        Ok((session, report))
    }

    pub fn set_storage_caps_active(&mut self, active: bool) {
        self.world.storage_caps_active = active;
    }

    /// Set the player's local empire name for offline single-player progression.
    pub fn set_empire_name(&mut self, name: &str) -> Result<(), SessionError> {
        let normalized = name.trim();
        if normalized.is_empty()
            || normalized.chars().count() > 24
            || normalized.chars().any(char::is_control)
        {
            return Err(SessionError::Engine(EngineError::InvalidCommand));
        }
        self.world.empire_name = normalized.to_owned();
        Ok(())
    }


    pub fn world_checksum(&self) -> u64 {
        legacy_import::world_state_checksum(&self.world)
    }

    /// Grant catalogue inventory from a validated quest, collection, or reward transaction.
    /// The native session does not infer rewards; callers must provide the exact source item ID.
    pub fn add_inventory_item(&mut self, item_id: i64, quantity: u32) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if item_id <= 0 || quantity == 0
            || !self.catalog.inventory_items.contains_key(&item_id)
        {
            return Err(SessionError::Engine(EngineError::InvalidInventoryItem));
        }
        let current = self.world.inventory.get(&item_id).copied().unwrap_or(0);
        let next = current.checked_add(quantity)
            .ok_or(SessionError::Engine(EngineError::InventoryAmountOverflow))?;
        self.world.inventory.insert(item_id, next);
        Ok(())
    }

    /// Purchase a catalogue inventory item from the native store using Cash.
    pub fn buy_inventory_item(&mut self, item_id: i64, quantity: u32) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if item_id <= 0 || quantity == 0 {
            return Err(SessionError::Engine(EngineError::InvalidInventoryItem));
        }
        let def = self.catalog.inventory_items.get(&item_id)
            .ok_or(SessionError::Engine(EngineError::InvalidInventoryItem))?;
        if def.cash_price <= 0 {
            return Err(SessionError::Engine(EngineError::InvalidInventoryItem));
        }
        let total_cash = def.cash_price.checked_mul(quantity as i64)
            .ok_or(SessionError::Engine(EngineError::ResourceOverflow))?;
        let cost = ResourceBundle { cash: total_cash, ..Default::default() };
        let next_resources = self.world.resources.checked_sub(cost)
            .ok_or(SessionError::Engine(EngineError::InsufficientResources))?;
        let current = self.world.inventory.get(&item_id).copied().unwrap_or(0);
        let next_qty = current.checked_add(quantity)
            .ok_or(SessionError::Engine(EngineError::InventoryAmountOverflow))?;
        self.world.resources = next_resources;
        self.world.inventory.insert(item_id, next_qty);
        Ok(())
    }

    /// Consume an owned inventory item for a validated purchase, quest, or game transaction.
    pub fn remove_inventory_item(
        &mut self,
        item_id: i64,
        quantity: u32,
    ) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if item_id <= 0 || quantity == 0
            || !self.catalog.inventory_items.contains_key(&item_id)
        {
            return Err(SessionError::Engine(EngineError::InvalidInventoryItem));
        }
        let available = self.world.inventory.get(&item_id).copied()
            .ok_or(SessionError::Engine(EngineError::InventoryItemMissing))?;
        if available < quantity {
            return Err(SessionError::Engine(EngineError::InsufficientInventoryItems));
        }
        let remaining = available - quantity;
        if remaining == 0 {
            self.world.inventory.remove(&item_id);
        } else {
            self.world.inventory.insert(item_id, remaining);
        }
        Ok(())
    }

    /// Upgrade a completed building along its exact source-catalogue upgrade link.
    pub fn upgrade_building(&mut self, instance_id: u64) -> Result<i64, SessionError> {
        self.upgrade_building_at(instance_id, current_unix_seconds())
    }

    pub fn upgrade_building_at(
        &mut self,
        instance_id: u64,
        now_unix_seconds: u64,
    ) -> Result<i64, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        self.complete_due_constructions(now_unix_seconds)?;
        let source_instance = self.world.buildings.get(&instance_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?
            .clone();
        if source_instance.owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        if source_instance.construction_complete_at > now_unix_seconds {
            return Err(SessionError::Engine(EngineError::BuildingUnderConstruction {
                remaining_seconds: source_instance.construction_complete_at - now_unix_seconds,
            }));
        }
        if self.world.worker_jobs.values()
            .any(|job| job.building_instance_id == instance_id)
        {
            return Err(SessionError::Engine(EngineError::UpgradeUnavailable));
        }
        let source_definition = self.catalog.buildings.get(&source_instance.definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        let target_id = source_definition.upgrade_to
            .ok_or(SessionError::Engine(EngineError::UpgradeUnavailable))?;
        let target = self.catalog.buildings.get(&target_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        if target.min_level > self.world.level {
            return Err(SessionError::BuildingLevelLocked {
                required: target.min_level,
                current: self.world.level,
            });
        }
        let next_resources = self.world.resources.checked_sub(target.cost)
            .ok_or(SessionError::Engine(EngineError::InsufficientResources))?;
        for (item_id, required) in &target.upgrade_inventory_requirements {
            let available = self.world.inventory.get(item_id).copied().unwrap_or(0);
            if available < *required {
                return Err(SessionError::Engine(EngineError::InsufficientInventoryItems));
            }
        }

        let rotated = source_instance.rotation_quadrants % 2 == 1;
        let (width, height) = if rotated {
            (target.height, target.width)
        } else {
            (target.width, target.height)
        };
        let position = source_instance.position;
        if width == 0 || height == 0 || position.x < 0 || position.y < 0
            || position.x as u32 + width as u32 > self.world.width as u32
            || position.y as u32 + height as u32 > self.world.height as u32
        {
            return Err(SessionError::Engine(EngineError::UpgradeCollision));
        }
        let right = position.x + width as i32;
        let bottom = position.y + height as i32;
        let overlaps = |other: &crate::BuildingInstance| {
            position.x < other.position.x + other.footprint_width as i32
                && right > other.position.x
                && position.y < other.position.y + other.footprint_height as i32
                && bottom > other.position.y
        };
        if self.world.buildings.values()
            .filter(|other| other.instance_id != instance_id)
            .any(overlaps)
            || self.world.units.values().any(|unit| {
                let in_new_footprint = |point: GridPoint| {
                    point.x >= position.x && point.y >= position.y
                        && point.x < right && point.y < bottom
                };
                in_new_footprint(unit.position)
                    || unit.movement_target.is_some_and(in_new_footprint)
            })
        {
            return Err(SessionError::Engine(EngineError::UpgradeCollision));
        }

        let construction_complete_at = if target.build_time_seconds > 0 {
            Some(now_unix_seconds.checked_add(target.build_time_seconds)
                .ok_or(SessionError::Engine(EngineError::TimeOverflow))?)
        } else {
            None
        };
        let mut next_world = self.world.clone();
        next_world.resources = next_resources;
        for (item_id, required) in &target.upgrade_inventory_requirements {
            let remaining = next_world.inventory.get(item_id).copied().unwrap_or(0) - *required;
            if remaining == 0 {
                next_world.inventory.remove(item_id);
            } else {
                next_world.inventory.insert(*item_id, remaining);
            }
        }
        let updated = next_world.buildings.get_mut(&instance_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?;
        updated.definition_id = target.id;
        updated.footprint_width = width;
        updated.footprint_height = height;
        updated.health = target.max_health;
        updated.level = 1;
        updated.collections_used = 0;
        updated.last_collected_at = now_unix_seconds;
        if let Some(completes_at) = construction_complete_at {
            updated.construction_started_at = now_unix_seconds;
            updated.construction_complete_at = completes_at;
            updated.construction_xp_pending = true;
        } else {
            updated.construction_started_at = 0;
            updated.construction_complete_at = 0;
            updated.construction_xp_pending = false;
            grant_experience(
                &mut next_world, target.experience_reward, &self.catalog.levels,
            )?;
        }
        self.world = next_world;
        Ok(target_id)
    }

    /// Create a prebuilt catalogue structure for deterministic starter-world seeding.
    /// This intentionally does not award player XP or start a construction timer.
    pub fn seed_building(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        rotation_quadrants: u8,
    ) -> Result<u64, SessionError> {
        self.seed_building_for_owner(definition_id, position, rotation_quadrants, PLAYER_SELF)
    }

    /// Seed a preserved map item using its original owner field.
    pub fn seed_building_for_owner(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        rotation_quadrants: u8,
        owner: u8,
    ) -> Result<u64, SessionError> {
        let definition = self.catalog.buildings.get(&definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        self.world.place_building_for_owner(definition, position, rotation_quadrants, owner)
            .map_err(SessionError::Engine)
    }

    /// Player-facing convenience API. All player placements use the original
    /// source build timer and minimum-level gate.
    pub fn place_building(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        rotation_quadrants: u8,
    ) -> Result<u64, SessionError> {
        self.place_building_at(
            definition_id, position, rotation_quadrants, current_unix_seconds(),
        )
    }

    pub fn place_building_at(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        rotation_quadrants: u8,
        placed_at_unix_seconds: u64,
    ) -> Result<u64, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        let definition = self.catalog.buildings.get(&definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        if definition.min_level > self.world.level {
            return Err(SessionError::BuildingLevelLocked {
                required: definition.min_level, current: self.world.level,
            });
        }
        if !definition.in_store {
            return Err(SessionError::Engine(EngineError::BuildingNotPurchasable));
        }
        let mut next_world = self.world.clone();
        let instance_id = next_world.place_building_at(
            definition, position, rotation_quadrants, placed_at_unix_seconds,
        ).map_err(SessionError::Engine)?;
        if definition.build_time_seconds == 0 {
            grant_experience(
                &mut next_world, definition.experience_reward, &self.catalog.levels,
            )?;
        }
        self.world = next_world;
        Ok(instance_id)
    }

    /// Mirrors the legacy map-item move command without changing costs or timers.
    pub fn move_building(
        &mut self,
        building_id: u64,
        position: GridPoint,
    ) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        let building = self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?;
        if building.owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        self.world.move_building(building_id, position)
            .map_err(SessionError::Engine)
    }

    pub fn collect_building(
        &mut self,
        building_id: u64,
        now_unix_seconds: u64,
    ) -> Result<CollectionResult, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?.owner != PLAYER_SELF
        {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        self.complete_due_constructions(now_unix_seconds)?;
        let definition_id = self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?
            .definition_id;
        let base_definition = self.catalog.buildings.get(&definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        let mut effective_definition = base_definition.clone();
        if base_definition.collect_resource != Some(ResourceKind::Cash) && bonuses.collection_bonus_pct > 0 {
            effective_definition.collect_amount = bonuses.scale_collection(base_definition.collect_amount);
        }
        let storage_limit = self.effective_limit_for(effective_definition.collect_resource);
        // Apply collection, XP, level changes, and level-up rewards atomically.
        let mut next_world = self.world.clone();
        let result = next_world.collect_building_with_limit(
            building_id, &effective_definition, now_unix_seconds, storage_limit,
        ).map_err(SessionError::Engine)?;
        advance_level_progression(&mut next_world, &self.catalog.levels)?;
        self.world = next_world;
        Ok(result)
    }

    /// Collect all ready player buildings and completed worker production shifts in one pass.
    pub fn collect_all_ready(&mut self, now_unix_seconds: u64) -> Result<(u32, ResourceBundle), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        self.complete_due_timers(now_unix_seconds)?;
        let building_ids: Vec<u64> = self.world.buildings.values()
            .filter(|b| b.owner == PLAYER_SELF && b.construction_complete_at == 0)
            .map(|b| b.instance_id)
            .collect();
        let mut collected_count = 0u32;
        let mut gained = ResourceBundle::default();
        for building_id in building_ids {
            if let Ok(result) = self.collect_building(building_id, now_unix_seconds) {
                collected_count += 1;
                match result.resource {
                    ResourceKind::Gold => gained.gold += result.amount,
                    ResourceKind::Cash => gained.cash += result.amount,
                    ResourceKind::Wood => gained.wood += result.amount,
                    ResourceKind::Oil => gained.oil += result.amount,
                    ResourceKind::Steel => gained.steel += result.amount,
                }
            }
        }
        let worker_ids: Vec<u64> = self.world.worker_jobs.keys().copied().collect();
        for worker_id in worker_ids {
            if let Ok(result) = self.claim_worker_production(worker_id, now_unix_seconds) {
                collected_count += 1;
                match result.resource {
                    ResourceKind::Gold => gained.gold += result.amount,
                    ResourceKind::Cash => gained.cash += result.amount,
                    ResourceKind::Wood => gained.wood += result.amount,
                    ResourceKind::Oil => gained.oil += result.amount,
                    ResourceKind::Steel => gained.steel += result.amount,
                }
            }
        }
        Ok((collected_count, gained))
    }

    fn effective_limit_for(&self, resource: Option<ResourceKind>) -> Option<i64> {
        if !self.world.storage_caps_active {
            return None;
        }
        let limits = calculate_effective_storage_limits(&self.world, &self.catalog);
        match resource? {
            ResourceKind::Gold => Some(limits.gold),
            ResourceKind::Wood => Some(limits.wood),
            ResourceKind::Oil => Some(limits.oil),
            ResourceKind::Steel => Some(limits.steel),
            ResourceKind::Cash => None,
        }
    }

    /// Assign one owned worker to a completed resource depot for a source-configured shift.
    /// The job is persisted and remains assigned until its reward is claimed.
    pub fn assign_worker(
        &mut self,
        worker_id: u64,
        building_id: u64,
        owner: u8,
        option_index: usize,
        now_unix_seconds: u64,
    ) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        if owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::InvalidOwner));
        }
        self.complete_due_constructions(now_unix_seconds)?;
        let worker = self.world.units.get(&worker_id)
            .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
        let worker_definition = self.catalog.units.get(&worker.definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        if !worker_definition.is_worker || !worker_definition.is_harvester
            || worker.owner != owner || worker.target_building.is_some()
            || worker.movement_target.is_some()
        {
            return Err(SessionError::Engine(EngineError::WorkerNotEligible));
        }
        if self.world.worker_jobs.contains_key(&worker_id) {
            return Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned));
        }

        let building = self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?;
        if building.owner != owner {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        let building_definition = self.catalog.buildings.get(&building.definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        let resource = building_definition.collect_resource
            .filter(|_| building_definition.collect_amount > 0)
            .filter(|_| building_definition.unit_capacity > 0)
            .ok_or(SessionError::Engine(EngineError::ProductionBuildingIneligible))?;
        if building.construction_complete_at > now_unix_seconds {
            return Err(SessionError::Engine(EngineError::BuildingUnderConstruction {
                remaining_seconds: building.construction_complete_at - now_unix_seconds,
            }));
        }
        if building_definition.min_level > self.world.level {
            return Err(SessionError::BuildingLevelLocked {
                required: building_definition.min_level,
                current: self.world.level,
            });
        }
        let assigned_count = self.world.worker_jobs.values()
            .filter(|job| job.building_instance_id == building_id)
            .count();
        if building_definition.unit_capacity == 0
            || assigned_count >= building_definition.unit_capacity as usize
        {
            return Err(SessionError::Engine(EngineError::ProductionCapacityReached));
        }
        let option = self.catalog.production.options.get(option_index)
            .ok_or(SessionError::Engine(EngineError::ProductionOptionMissing))?;
        let completes_at = now_unix_seconds.checked_add(option.duration_seconds)
            .ok_or(SessionError::Engine(EngineError::ProductionTimeOverflow))?;
        let scaled_amount = building_definition.collect_amount
            .checked_mul(option.multiplier_milli as i64)
            .ok_or(SessionError::Engine(EngineError::ProductionYieldInvalid))?;
        // Resource balances are integral. Preserve the source multiplier as fixed
        // thousandths and round the shift yield down to a whole resource unit.
        let amount = scaled_amount / 1_000;
        if amount <= 0 {
            return Err(SessionError::Engine(EngineError::ProductionYieldInvalid));
        }
        let job = WorkerProductionJob {
            worker_instance_id: worker_id,
            building_instance_id: building_id,
            owner,
            resource,
            amount,
            multiplier_milli: option.multiplier_milli,
            started_at: now_unix_seconds,
            completes_at,
        };
        self.world.worker_jobs.insert(worker_id, job);
        Ok(())
    }

    /// Claim a completed worker shift and return the worker to the available pool.
    pub fn claim_worker_production(
        &mut self,
        worker_id: u64,
        now_unix_seconds: u64,
    ) -> Result<WorkerProductionResult, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        let job = self.world.worker_jobs.get(&worker_id)
            .ok_or(SessionError::Engine(EngineError::WorkerNotEligible))?
            .clone();

        // A completed timer is not sufficient by itself: both participants must
        // still exist and retain the ownership/role that made the job eligible.
        let worker = self.world.units.get(&worker_id)
            .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
        if worker.owner != job.owner {
            return Err(SessionError::Engine(EngineError::WorkerNotEligible));
        }
        let worker_definition = self.catalog.units.get(&worker.definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        if !worker_definition.is_worker || !worker_definition.is_harvester {
            return Err(SessionError::Engine(EngineError::WorkerNotEligible));
        }

        let building = self.world.buildings.get(&job.building_instance_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?;
        if building.owner != job.owner {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        let building_definition = self.catalog.buildings.get(&building.definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        if building_definition.collect_resource != Some(job.resource)
            || building_definition.collect_amount <= 0
            || building_definition.unit_capacity == 0
        {
            return Err(SessionError::Engine(EngineError::ProductionBuildingIneligible));
        }

        if now_unix_seconds < job.completes_at {
            return Err(SessionError::Engine(EngineError::ProductionNotReady {
                remaining_seconds: job.completes_at - now_unix_seconds,
            }));
        }
        let storage_limit = self.effective_limit_for(Some(job.resource));
        let (next_resources, granted_amount) = self.world.resources
            .checked_add_capped(job.resource, job.amount, storage_limit)
            .map_err(SessionError::Engine)?;
        self.world.resources = next_resources;
        self.world.record_resource_collection(job.resource, granted_amount);
        self.world.worker_jobs.remove(&worker_id);
        Ok(WorkerProductionResult {
            amount: granted_amount,
            resource: job.resource,
            worker_instance_id: worker_id,
            building_instance_id: job.building_instance_id,
        })
    }

    /// Add a pre-existing unit to a seeded/restored scenario without granting training XP.
    pub fn seed_unit(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        owner: u8,
    ) -> Result<u64, SessionError> {
        let definition = self.catalog.units.get(&definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        self.world.spawn_unit(definition, position, owner)
            .map_err(SessionError::Engine)
    }

    /// Player-facing convenience API. Training is never an unrestricted spawn:
    /// it requires an unlocked unit and a completed matching facility.
    pub fn spawn_unit(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        owner: u8,
    ) -> Result<u64, SessionError> {
        self.train_unit(definition_id, position, owner, current_unix_seconds())
    }

    /// Player-facing training path. Unlike the starter-village seed path, this
    /// requires the source level and a placed, eligible training facility.
    pub fn train_unit(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        owner: u8,
        now_unix_seconds: u64,
    ) -> Result<u64, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        if owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::InvalidOwner));
        }
        self.complete_due_constructions(now_unix_seconds)?;
        let definition = self.catalog.units.get(&definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        if definition.min_level > self.world.level {
            return Err(SessionError::UnitLevelLocked {
                required: definition.min_level, current: self.world.level,
            });
        }
        let has_facility = self.world.buildings.values().any(|building| {
            building.owner == owner
                && self.catalog.buildings.get(&building.definition_id).is_some_and(|facility| {
                facility.min_level <= self.world.level
                    && building.construction_complete_at == 0
                    && facility.trains_unit_ids.contains(&definition_id)
            })
        });
        if !has_facility {
            return Err(SessionError::TrainingFacilityMissing(definition_id));
        }

        // Population is enforced by the authoritative simulation, not only by the
        // Android palette. Use the same capacity calculation exposed in snapshots.
        let population = calculate_population_snapshot(&self.world, &self.catalog);
        let queued_pop: u64 = self.world.training_queue.iter()
            .map(|entry| entry.population_reserved as u64)
            .sum();
        let required_population = population.used
            .saturating_add(queued_pop)
            .saturating_add(definition.population as u64);
        if required_population > population.estimated_capacity {
            return Err(SessionError::Engine(EngineError::PopulationLimitReached));
        }

        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        let max_hp = bonuses.scale_unit_hp(definition.max_health);
        let mut next_world = self.world.clone();
        let instance_id = next_world.spawn_unit_with_hp(definition, position, owner, max_hp)
            .map_err(SessionError::Engine)?;
        if owner == PLAYER_SELF {
            next_world.record_unit_trained(definition_id);
        }
        grant_experience(
            &mut next_world, definition.experience_reward, &self.catalog.levels,
        )?;
        self.world = next_world;
        Ok(instance_id)
    }

    /// Queue a unit for timed training inside a completed training facility.
    pub fn enqueue_unit_training(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        owner: u8,
        now_unix_seconds: u64,
    ) -> Result<u64, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        if owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::InvalidOwner));
        }
        if self.world.training_queue.len() >= 12 {
            return Err(SessionError::TrainingQueueFull);
        }
        self.complete_due_timers(now_unix_seconds)?;
        let definition = self.catalog.units.get(&definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        if definition.min_level > self.world.level {
            return Err(SessionError::UnitLevelLocked {
                required: definition.min_level, current: self.world.level,
            });
        }
        let has_facility = self.world.buildings.values().any(|building| {
            building.owner == owner
                && self.catalog.buildings.get(&building.definition_id).is_some_and(|facility| {
                    facility.min_level <= self.world.level
                        && building.construction_complete_at == 0
                        && facility.trains_unit_ids.contains(&definition_id)
                })
        });
        if !has_facility {
            return Err(SessionError::TrainingFacilityMissing(definition_id));
        }
        if position.x < 0 || position.y < 0
            || position.x >= self.world.width as i32
            || position.y >= self.world.height as i32
        {
            return Err(SessionError::Engine(EngineError::OutOfBounds));
        }
        let population = calculate_population_snapshot(&self.world, &self.catalog);
        let queued_pop: u64 = self.world.training_queue.iter()
            .map(|entry| entry.population_reserved as u64)
            .sum();
        let required_population = population.used
            .saturating_add(queued_pop)
            .saturating_add(definition.population as u64);
        if required_population > population.estimated_capacity {
            return Err(SessionError::Engine(EngineError::PopulationLimitReached));
        }

        let next_resources = self.world.resources.checked_sub(definition.cost)
            .ok_or(SessionError::Engine(EngineError::InsufficientResources))?;
        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        let base_secs = ((definition.population.max(1) as u64) * 5).clamp(5, 45);
        let reduction = bonuses.training_speed_bonus_pct.min(75) as u64;
        let duration = ((base_secs * (100 - reduction)) / 100).max(2);
        let queue_start = self.world.training_queue.last()
            .map(|last| last.completes_at.max(now_unix_seconds))
            .unwrap_or(now_unix_seconds);
        let completes_at = queue_start.checked_add(duration)
            .ok_or(SessionError::Engine(EngineError::TimeOverflow))?;

        let queue_id = self.world.next_instance_id;
        self.world.next_instance_id = queue_id.checked_add(1)
            .ok_or(SessionError::Engine(EngineError::IdExhausted))?;
        self.world.resources = next_resources;
        self.world.training_queue.push(TrainingQueueItem {
            queue_id,
            definition_id,
            spawn_position: position,
            owner,
            started_at: queue_start,
            completes_at,
            population_reserved: definition.population,
        });
        Ok(queue_id)
    }

    pub fn cancel_training_queue_item(&mut self, queue_id: u64) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        let index = self.world.training_queue.iter()
            .position(|entry| entry.queue_id == queue_id)
            .ok_or(SessionError::TrainingQueueItemMissing)?;
        let item = self.world.training_queue.remove(index);
        if let Some(def) = self.catalog.units.get(&item.definition_id) {
            self.world.resources.gold = self.world.resources.gold.saturating_add(def.cost.gold);
            self.world.resources.cash = self.world.resources.cash.saturating_add(def.cost.cash);
            self.world.resources.wood = self.world.resources.wood.saturating_add(def.cost.wood);
            self.world.resources.oil = self.world.resources.oil.saturating_add(def.cost.oil);
            self.world.resources.steel = self.world.resources.steel.saturating_add(def.cost.steel);
        }
        // Re-chain queued completion timestamps after removing a mid-queue slot.
        let mut cursor = if index == 0 {
            item.started_at
        } else {
            self.world.training_queue[index - 1].completes_at
        };
        for entry in self.world.training_queue.iter_mut().skip(index) {
            let duration = entry.completes_at.saturating_sub(entry.started_at).max(1);
            entry.started_at = cursor;
            entry.completes_at = cursor.saturating_add(duration);
            cursor = entry.completes_at;
        }
        Ok(())
    }

    pub fn order_unit_move(
        &mut self,
        unit_id: u64,
        target: GridPoint,
    ) -> Result<(), SessionError> {
        let unit = self.world.units.get(&unit_id)
            .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
        if unit.owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::UnitNotOwned));
        }
        if self.world.worker_jobs.contains_key(&unit_id) {
            return Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned));
        }
        let start = unit.position;
        let domain = self.catalog.units.get(&unit.definition_id)
            .map(|def| def.domain)
            .unwrap_or(UnitDomain::Ground);

        // Preserve the normal out-of-bounds/occupied error semantics while keeping
        // the world unchanged until the route preflight has succeeded.
        let mut next_world = self.world.clone();
        next_world.order_unit_move_for_domain(unit_id, target, domain)
            .map_err(SessionError::Engine)?;
        let path = crate::find_path_for_domain(
            &self.world,
            start,
            target,
            domain,
            MAX_PATH_EXPANSIONS_PER_TICK,
        ).map_err(SessionError::Engine)?;
        if start != target && path.len() <= 1 {
            return Err(SessionError::Engine(EngineError::PathNotFound));
        }
        self.world = next_world;
        Ok(())
    }

    /// Issue one atomic move order for a small player-selected unit group.
    /// Each member receives a distinct nearby destination so they do not all reserve one cell.
    pub fn order_units_move(
        &mut self,
        unit_ids: &[u64],
        target: GridPoint,
    ) -> Result<(), SessionError> {
        if unit_ids.len() < 2 || unit_ids.len() > 16
            || target.x < 0 || target.y < 0
            || target.x >= self.world.width as i32
            || target.y >= self.world.height as i32
        {
            return Err(SessionError::Engine(EngineError::InvalidCommand));
        }
        let mut unique_ids = std::collections::BTreeSet::new();
        if unit_ids.iter().any(|id| !unique_ids.insert(*id)) {
            return Err(SessionError::Engine(EngineError::InvalidCommand));
        }

        // Resolve every member on a private copy. Any invalid owner, worker assignment,
        // or unavailable destination aborts the entire order without moving earlier units.
        let mut next_world = self.world.clone();
        for unit_id in unit_ids {
            let unit = next_world.units.get(unit_id)
                .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
            if unit.owner != PLAYER_SELF {
                return Err(SessionError::Engine(EngineError::UnitNotOwned));
            }
            if next_world.worker_jobs.contains_key(unit_id) {
                return Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned));
            }
            let start = unit.position;
            let domain = self.catalog.units.get(&unit.definition_id)
                .map(|definition| definition.domain)
                .unwrap_or(UnitDomain::Ground);

            let mut assigned = false;
            let mut last_error = EngineError::Occupied;
            'search: for radius in 0..=4_i32 {
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx.abs().max(dy.abs()) != radius {
                            continue;
                        }
                        let destination = GridPoint {
                            x: target.x.saturating_add(dx),
                            y: target.y.saturating_add(dy),
                        };
                        if destination.x < 0 || destination.y < 0
                            || destination.x >= next_world.width as i32
                            || destination.y >= next_world.height as i32
                        {
                            continue;
                        }
                        // Validate reachability before reserving the order. A free target
                        // cell behind a complete building barrier is not a valid group destination.
                        match crate::find_path_for_domain(
                            &next_world,
                            start,
                            destination,
                            domain,
                            MAX_PATH_EXPANSIONS_PER_TICK,
                        ) {
                            Ok(path) if path.len() > 1 || start == destination => {}
                            Ok(_) => {
                                last_error = EngineError::PathNotFound;
                                continue;
                            }
                            Err(error) => {
                                last_error = error;
                                continue;
                            }
                        }
                        match next_world.order_unit_move_for_domain(*unit_id, destination, domain) {
                            Ok(()) => {
                                assigned = true;
                                break 'search;
                            }
                            Err(error) => last_error = error,
                        }
                    }
                }
            }
            if !assigned {
                return Err(SessionError::Engine(last_error));
            }
        }

        next_world.lifetime_group_move_orders =
            next_world.lifetime_group_move_orders.saturating_add(1);
        self.world = next_world;
        Ok(())
    }

    pub fn order_unit_attack(
        &mut self,
        unit_id: u64,
        target_building_id: u64,
    ) -> Result<(), SessionError> {
        let unit = self.world.units.get(&unit_id)
            .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
        if unit.owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::UnitNotOwned));
        }
        if self.world.worker_jobs.contains_key(&unit_id) {
            return Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned));
        }
        if self.catalog.units.get(&unit.definition_id).is_some_and(|d| d.is_worker || d.damage == 0) {
            return Err(SessionError::Engine(EngineError::WorkerNotEligible));
        }
        let target = self.world.buildings.get(&target_building_id)
            .ok_or(SessionError::Engine(EngineError::TargetMissing))?;
        if target.owner == unit.owner {
            return Err(SessionError::Engine(EngineError::FriendlyTarget));
        }
        self.world.order_unit_attack(unit_id, target_building_id).map_err(SessionError::Engine)
    }

    pub fn order_unit_attack_unit(
        &mut self,
        unit_id: u64,
        target_unit_id: u64,
    ) -> Result<(), SessionError> {
        let unit = self.world.units.get(&unit_id)
            .ok_or(SessionError::Engine(EngineError::UnitMissing))?;
        if unit.owner != PLAYER_SELF {
            return Err(SessionError::Engine(EngineError::UnitNotOwned));
        }
        if self.world.worker_jobs.contains_key(&unit_id) {
            return Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned));
        }
        if self.catalog.units.get(&unit.definition_id).is_some_and(|d| d.is_worker || d.damage == 0) {
            return Err(SessionError::Engine(EngineError::WorkerNotEligible));
        }
        let target = self.world.units.get(&target_unit_id)
            .ok_or(SessionError::Engine(EngineError::TargetMissing))?;
        if target.owner == unit.owner {
            return Err(SessionError::Engine(EngineError::FriendlyTarget));
        }
        self.world.order_unit_attack_unit(unit_id, target_unit_id).map_err(SessionError::Engine)
    }

    /// Start researching a Research Lab upgrade.
    pub fn start_research(&mut self, tech_id: &str, now_unix_seconds: u64) -> Result<(), SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        self.complete_due_timers(now_unix_seconds)?;
        if self.world.active_research.is_some() {
            return Err(SessionError::ResearchActive);
        }
        let tech = research::find_research_tech(tech_id)
            .ok_or(SessionError::ResearchUnavailable)?;
        if self.world.completed_research.contains(&tech.id) {
            return Err(SessionError::ResearchAlreadyCompleted);
        }
        if tech.min_level > self.world.level {
            return Err(SessionError::BuildingLevelLocked {
                required: tech.min_level, current: self.world.level,
            });
        }
        if !tech.prerequisite_ids.iter().all(|req| self.world.completed_research.contains(req)) {
            return Err(SessionError::ResearchUnavailable);
        }
        let has_lab = self.world.buildings.values().any(|b| {
            b.owner == PLAYER_SELF
                && b.construction_complete_at == 0
                && (b.definition_id == RESEARCH_LAB_DEFINITION_ID
                    || (!tech.requires_dedicated_lab
                        && (b.definition_id == COMMAND_CENTER_DEFINITION_ID
                            || b.definition_id == ACADEMY_DEFINITION_ID)))
        });
        if !has_lab {
            return Err(SessionError::ResearchUnavailable);
        }
        let next_resources = self.world.resources.checked_sub(tech.cost)
            .ok_or(SessionError::Engine(EngineError::InsufficientResources))?;
        for (item_id, required) in &tech.required_inventory {
            let have = self.world.inventory.get(item_id).copied().unwrap_or(0);
            if have < *required {
                return Err(SessionError::Engine(EngineError::InsufficientInventoryItems));
            }
        }
        let completes_at = now_unix_seconds.checked_add(tech.duration_seconds)
            .ok_or(SessionError::Engine(EngineError::TimeOverflow))?;
        self.world.resources = next_resources;
        for (item_id, required) in &tech.required_inventory {
            let rem = self.world.inventory.get(item_id).copied().unwrap_or(0) - *required;
            if rem == 0 {
                self.world.inventory.remove(item_id);
            } else {
                self.world.inventory.insert(*item_id, rem);
            }
        }
        self.world.active_research = Some(ResearchJob {
            tech_id: tech.id,
            started_at: now_unix_seconds,
            completes_at,
        });
        Ok(())
    }

    /// Cancel the currently active Research Lab job and refund spent resources and items.
    pub fn cancel_research(&mut self) -> Result<String, SessionError> {
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        let job = self.world.active_research.take()
            .ok_or(SessionError::ResearchUnavailable)?;
        if let Some(tech) = research::find_research_tech(&job.tech_id) {
            self.world.resources.gold = self.world.resources.gold.saturating_add(tech.cost.gold);
            self.world.resources.cash = self.world.resources.cash.saturating_add(tech.cost.cash);
            self.world.resources.wood = self.world.resources.wood.saturating_add(tech.cost.wood);
            self.world.resources.oil = self.world.resources.oil.saturating_add(tech.cost.oil);
            self.world.resources.steel = self.world.resources.steel.saturating_add(tech.cost.steel);
            for (item_id, qty) in tech.required_inventory {
                let cur = self.world.inventory.get(&item_id).copied().unwrap_or(0);
                self.world.inventory.insert(item_id, cur.saturating_add(qty));
            }
        }
        Ok(job.tech_id)
    }

    /// Launch an offline campaign mission while safely backing up the player's home empire.
    pub fn start_campaign(&mut self, stage_id: u32, now_unix_seconds: u64) -> Result<(), SessionError> {
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        if self.world.active_campaign.is_some() {
            return Err(SessionError::CampaignActive);
        }
        self.complete_due_timers(now_unix_seconds)?;
        let stage = campaign::find_campaign_stage(stage_id)
            .ok_or(SessionError::CampaignLocked)?;
        if !campaign::is_stage_unlocked(&stage, self.world.level, &self.world.completed_campaigns) {
            return Err(SessionError::CampaignLocked);
        }
        let player_squad: Vec<crate::UnitInstance> = self.world.units.values()
            .filter(|unit| unit.owner == PLAYER_SELF && !self.world.worker_jobs.contains_key(&unit.instance_id))
            .filter(|unit| {
                self.catalog.units.get(&unit.definition_id).is_some_and(|def| !def.is_worker && def.damage > 0)
            })
            .cloned()
            .collect();
        if player_squad.is_empty() {
            return Err(SessionError::Engine(EngineError::UnitMissing));
        }

        let backup = ActiveCampaignState {
            stage_id,
            started_at: now_unix_seconds,
            outcome: CampaignBattleOutcome::Ongoing,
            reward_claimed: false,
            home_width: self.world.width,
            home_height: self.world.height,
            home_buildings: std::mem::take(&mut self.world.buildings),
            home_units: std::mem::take(&mut self.world.units),
            home_worker_jobs: std::mem::take(&mut self.world.worker_jobs),
            home_training_queue: std::mem::take(&mut self.world.training_queue),
            home_next_instance_id: self.world.next_instance_id,
            home_tick: self.world.tick,
        };
        let saved_resources = self.world.resources;
        self.world.width = stage.map_width;
        self.world.height = stage.map_height;
        self.world.next_instance_id = 1;
        self.world.tick = 0;

        for placed in &stage.enemy_buildings {
            if let Some(def) = self.catalog.buildings.get(&placed.definition_id) {
                let id = self.world.next_instance_id;
                self.world.next_instance_id += 1;
                let rotated = placed.rotation_quadrants % 2 == 1;
                let (w, h) = if rotated { (def.height, def.width) } else { (def.width, def.height) };
                self.world.buildings.insert(id, crate::BuildingInstance {
                    instance_id: id,
                    definition_id: def.id,
                    position: placed.position,
                    rotation_quadrants: placed.rotation_quadrants % 4,
                    footprint_width: w,
                    footprint_height: h,
                    health: def.max_health,
                    level: 1,
                    owner: PLAYER_ENEMY,
                    collections_used: 0,
                    last_collected_at: 0,
                    construction_started_at: 0,
                    construction_complete_at: 0,
                    construction_xp_pending: false,
                    attack_cooldown: 0,
                });
            }
        }
        for enemy_unit in &stage.enemy_units {
            if let Some(def) = self.catalog.units.get(&enemy_unit.definition_id) {
                let id = self.world.next_instance_id;
                self.world.next_instance_id += 1;
                self.world.units.insert(id, crate::UnitInstance {
                    instance_id: id,
                    definition_id: def.id,
                    position: enemy_unit.position,
                    health: def.max_health,
                    target_building: None,
                    target_unit: None,
                    movement_target: None,
                    attack_cooldown: 0,
                    owner: PLAYER_ENEMY,
                });
            }
        }
        // Deploy player squad onto clear cells in the deploy zone without overlapping enemies.
        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        let mut deploy_cursor = 0usize;
        for mut unit in player_squad {
            let domain = self.catalog.units.get(&unit.definition_id)
                .map(|def| def.domain)
                .unwrap_or(UnitDomain::Ground);
            let mut chosen: Option<GridPoint> = None;
            while deploy_cursor < stage.deploy_zone.len() {
                let candidate = stage.deploy_zone[deploy_cursor];
                deploy_cursor += 1;
                if is_campaign_deploy_cell_clear(&self.world, candidate, domain) {
                    chosen = Some(candidate);
                    break;
                }
            }
            let spawn_pos = chosen.or_else(|| {
                find_clear_spawn_near(&self.world, GridPoint { x: 1, y: 4 }, domain)
            });
            let Some(pos) = spawn_pos else { break };
            let id = self.world.next_instance_id;
            self.world.next_instance_id += 1;
            unit.instance_id = id;
            unit.position = pos;
            if let Some(def) = self.catalog.units.get(&unit.definition_id) {
                unit.health = bonuses.scale_unit_hp(def.max_health).max(unit.health);
            }
            unit.target_building = None;
            unit.target_unit = None;
            unit.movement_target = None;
            unit.attack_cooldown = 0;
            self.world.units.insert(id, unit);
        }
        self.world.resources = saved_resources;
        self.world.active_campaign = Some(backup);
        self.last_combat_events.clear();
        Ok(())
    }

    /// Exit the active campaign, restore the player's home empire, and deliver first-clear rewards on Victory.
    /// Returns `true` when rewards were newly granted, or `false` on retreat/defeat/replay.
    pub fn finish_campaign(&mut self, now_unix_seconds: u64) -> Result<bool, SessionError> {
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        let active = self.world.active_campaign.take()
            .ok_or(SessionError::CampaignNotActive)?;
        self.world.width = active.home_width;
        self.world.height = active.home_height;
        self.world.buildings = active.home_buildings;
        self.world.units = active.home_units;
        self.world.worker_jobs = active.home_worker_jobs;
        self.world.training_queue = active.home_training_queue;
        self.world.next_instance_id = active.home_next_instance_id;
        self.world.tick = active.home_tick;
        self.last_combat_events.clear();

        let mut granted_reward = false;
        if active.outcome == CampaignBattleOutcome::Victory {
            self.world.completed_campaigns.insert(active.stage_id);
            if !self.world.claimed_campaigns.contains(&active.stage_id) {
                self.world.claimed_campaigns.insert(active.stage_id);
                if let Some(stage) = campaign::find_campaign_stage(active.stage_id) {
                    let reward = stage.reward_resources;
                    for (kind, amount) in [
                        (ResourceKind::Gold, reward.gold),
                        (ResourceKind::Cash, reward.cash),
                        (ResourceKind::Wood, reward.wood),
                        (ResourceKind::Oil, reward.oil),
                        (ResourceKind::Steel, reward.steel),
                    ] {
                        if amount > 0 {
                            let limit = self.effective_limit_for(Some(kind));
                            if let Ok((next_res, _)) = self.world.resources.checked_add_capped(kind, amount, limit) {
                                self.world.resources = next_res;
                            }
                        }
                    }
                    grant_experience(&mut self.world, stage.reward_experience, &self.catalog.levels)?;
                    for (item_id, qty) in stage.reward_inventory {
                        if qty > 0 && self.catalog.inventory_items.contains_key(&item_id) {
                            let cur = self.world.inventory.get(&item_id).copied().unwrap_or(0);
                            self.world.inventory.insert(item_id, cur.saturating_add(qty));
                        }
                    }
                    granted_reward = true;
                }
            }
        }
        self.complete_due_timers(now_unix_seconds)?;
        Ok(granted_reward)
    }

    pub fn goal_progress(&self, goal_id: i64) -> Option<(u64, u64, bool)> {
        let goal = self.catalog.goals.iter().find(|entry| entry.id == goal_id)?;
        let eval = evaluate_goal_progress(&self.world, &self.catalog, goal);
        Some((eval.progress, eval.target, eval.completed))
    }

    /// Claim a verified one-time catalogue goal gold reward, guarded against incomplete goals
    /// and duplicate claims.
    pub fn claim_goal(&mut self, goal_id: i64) -> Result<i64, SessionError> {
        let goal = self.catalog.goals.iter().find(|entry| entry.id == goal_id)
            .ok_or(SessionError::GoalMissing)?
            .clone();
        if self.world.claimed_goals.contains(&goal_id) {
            return Err(SessionError::GoalAlreadyClaimed);
        }
        let eval = evaluate_goal_progress(&self.world, &self.catalog, &goal);
        if !eval.completed {
            return Err(SessionError::GoalNotCompleted);
        }
        let granted_reward = if goal.reward > 0 {
            let limit = self.effective_limit_for(Some(ResourceKind::Gold));
            let (next_res, granted) = self.world.resources
                .checked_add_capped(ResourceKind::Gold, goal.reward, limit)
                .map_err(SessionError::Engine)?;
            self.world.resources = next_res;
            granted
        } else {
            0
        };
        self.world.claimed_goals.insert(goal_id);
        Ok(granted_reward)
    }

    /// Execute a verified, sequenced command envelope and return pre/post state checksums.
    pub fn apply_verified_command_json(
        &mut self,
        command_json: &str,
    ) -> Result<CommandReceipt, SessionError> {
        let envelope: CommandEnvelope = serde_json::from_str(command_json)
            .map_err(SessionError::SnapshotJson)?;
        if envelope.seq != self.world.command_seq.saturating_add(1) {
            return Err(SessionError::Engine(EngineError::InvalidCommand));
        }
        let checksum_before = self.world_checksum();
        match envelope.command {
            VerifiedCommandKind::PlaceBuilding { definition_id, x, y, rotation, timestamp } => {
                self.place_building_at(definition_id, GridPoint { x, y }, rotation, timestamp)?;
            }
            VerifiedCommandKind::MoveBuilding { building_id, x, y } => {
                self.move_building(building_id, GridPoint { x, y })?;
            }
            VerifiedCommandKind::CollectBuilding { building_id, timestamp } => {
                self.collect_building(building_id, timestamp)?;
            }
            VerifiedCommandKind::CollectAllReady { timestamp } => {
                self.collect_all_ready(timestamp)?;
            }
            VerifiedCommandKind::TrainUnit { definition_id, x, y, timestamp } => {
                self.train_unit(definition_id, GridPoint { x, y }, PLAYER_SELF, timestamp)?;
            }
            VerifiedCommandKind::OrderMove { unit_id, x, y } => {
                self.order_unit_move(unit_id, GridPoint { x, y })?;
            }
            VerifiedCommandKind::OrderMoveGroup { unit_ids, x, y } => {
                self.order_units_move(&unit_ids, GridPoint { x, y })?;
            }
            VerifiedCommandKind::OrderAttackBuilding { unit_id, target_building_id } => {
                self.order_unit_attack(unit_id, target_building_id)?;
            }
            VerifiedCommandKind::OrderAttackUnit { unit_id, target_unit_id } => {
                self.order_unit_attack_unit(unit_id, target_unit_id)?;
            }
            VerifiedCommandKind::StartResearch { tech_id, timestamp } => {
                self.start_research(&tech_id, timestamp)?;
            }
            VerifiedCommandKind::StartCampaign { stage_id, timestamp } => {
                self.start_campaign(stage_id, timestamp)?;
            }
            VerifiedCommandKind::ClaimGoal { goal_id } => {
                self.claim_goal(goal_id)?;
            }
            VerifiedCommandKind::SetEmpireName { name } => {
                self.set_empire_name(&name)?;
            }
            VerifiedCommandKind::AdvanceTick => {
                self.advance_tick()?;
            }
        }
        self.world.command_seq = envelope.seq;
        let checksum_after = self.world_checksum();
        Ok(CommandReceipt {
            seq: envelope.seq,
            checksum_before,
            checksum_after,
        })
    }

    fn record_combat_statistics(&self, next_world: &mut World, events: &[CombatEvent]) {
        for event in events {
            if !event.target_destroyed {
                continue;
            }
            let attacker_is_player = if event.attacker_is_building {
                self.world.buildings.get(&event.attacker_id)
                    .is_some_and(|building| building.owner == PLAYER_SELF)
            } else {
                self.world.units.get(&event.attacker_id)
                    .is_some_and(|unit| unit.owner == PLAYER_SELF)
            };
            if !attacker_is_player {
                continue;
            }

            if event.target_is_unit {
                let Some(target) = self.world.units.get(&event.target_id) else { continue };
                if target.owner != PLAYER_ENEMY {
                    continue;
                }
                next_world.enemy_units_defeated =
                    next_world.enemy_units_defeated.saturating_add(1);
                if self.catalog.units.get(&target.definition_id).is_some_and(|definition| {
                    definition.name.to_ascii_lowercase().contains("troll")
                }) {
                    next_world.trolls_defeated = next_world.trolls_defeated.saturating_add(1);
                }
            } else {
                let Some(target) = self.world.buildings.get(&event.target_id) else { continue };
                if target.owner == PLAYER_ENEMY {
                    next_world.enemy_buildings_destroyed =
                        next_world.enemy_buildings_destroyed.saturating_add(1);
                }
            }
        }
    }

    pub fn advance_tick(&mut self) -> Result<&[CombatEvent], SessionError> {
        // Resolve the entire simulation tick on a private copy. Pathfinding or combat
        // failures must not leave earlier unit movements, removals, or tick increments
        // committed while later units in the same tick failed to resolve.
        let mut next_world = self.world.clone();
        let bonuses = research::compute_research_bonuses(&next_world.completed_research);
        let combat_events = advance_simulation_tick_full(
            &mut next_world,
            &self.catalog.buildings,
            &self.catalog.units,
            bonuses,
            MAX_PATH_EXPANSIONS_PER_TICK,
        ).map_err(SessionError::Engine)?;
        self.record_combat_statistics(&mut next_world, &combat_events);

        // Release assignments whose worker or production building no longer exists,
        // but only after the full tick has resolved successfully.
        let live_workers: std::collections::BTreeSet<u64> =
            next_world.units.keys().copied().collect();
        let live_buildings: std::collections::BTreeSet<u64> =
            next_world.buildings.keys().copied().collect();
        next_world.worker_jobs.retain(|worker_id, job| {
            live_workers.contains(worker_id)
                && live_buildings.contains(&job.building_instance_id)
        });

        // Evaluate win/loss conditions when inside an active offline campaign.
        if let Some(active) = next_world.active_campaign.as_mut() {
            let enemies_left = next_world.buildings.values()
                .filter(|b| b.owner == PLAYER_ENEMY).count()
                + next_world.units.values().filter(|u| u.owner == PLAYER_ENEMY).count();
            let players_left = next_world.units.values()
                .filter(|u| u.owner == PLAYER_SELF).count();
            if enemies_left == 0 {
                active.outcome = CampaignBattleOutcome::Victory;
            } else if players_left == 0 {
                active.outcome = CampaignBattleOutcome::Defeat;
            }
        }

        self.world = next_world;
        self.last_combat_events = combat_events;
        Ok(&self.last_combat_events)
    }

    fn complete_due_constructions(
        &mut self,
        now_unix_seconds: u64,
    ) -> Result<(), SessionError> {
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        let due: Vec<(u64, i64)> = self.world.buildings.values()
            .filter(|building| {
                building.construction_xp_pending
                    && building.construction_complete_at > 0
                    && building.construction_complete_at <= now_unix_seconds
            })
            .map(|building| (building.instance_id, building.definition_id))
            .collect();
        if due.is_empty() {
            return Ok(());
        }

        // Complete all due buildings and award their catalogue XP as one atomic
        // state transition so overflow cannot leave a partially completed batch.
        let mut next_world = self.world.clone();
        for (instance_id, definition_id) in due {
            let reward = self.catalog.buildings.get(&definition_id)
                .ok_or(SessionError::BuildingDefinitionMissing)?
                .experience_reward;
            {
                let building = next_world.buildings.get_mut(&instance_id)
                    .ok_or(SessionError::Engine(EngineError::BuildingMissing))?;
                building.construction_started_at = 0;
                building.construction_complete_at = 0;
                building.construction_xp_pending = false;
            }
            grant_experience(&mut next_world, reward, &self.catalog.levels)?;
        }
        self.world = next_world;
        Ok(())
    }

    fn complete_due_timers(&mut self, now_unix_seconds: u64) -> Result<(), SessionError> {
        self.complete_due_constructions(now_unix_seconds)?;
        self.complete_due_research(now_unix_seconds)?;
        self.complete_due_training_queue(now_unix_seconds)?;
        Ok(())
    }

    fn complete_due_research(&mut self, now_unix_seconds: u64) -> Result<(), SessionError> {
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        let Some(job) = self.world.active_research.clone() else {
            return Ok(());
        };
        if job.completes_at > now_unix_seconds {
            return Ok(());
        }
        self.world.active_research = None;
        self.world.completed_research.insert(job.tech_id.clone());
        if let Some(tech) = research::find_research_tech(&job.tech_id) {
            grant_experience(&mut self.world, tech.experience_reward, &self.catalog.levels)?;
            if tech.unit_hp_bonus_pct > 0 {
                let bonuses = research::compute_research_bonuses(&self.world.completed_research);
                for unit in self.world.units.values_mut().filter(|u| u.owner == PLAYER_SELF) {
                    if let Some(def) = self.catalog.units.get(&unit.definition_id) {
                        let new_max = bonuses.scale_unit_hp(def.max_health);
                        if new_max > unit.health {
                            let boost = ((def.max_health as u64 * tech.unit_hp_bonus_pct as u64) + 50) / 100;
                            unit.health = unit.health.saturating_add(boost as u32).min(new_max);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn complete_due_training_queue(&mut self, now_unix_seconds: u64) -> Result<(), SessionError> {
        if now_unix_seconds == 0 {
            return Err(SessionError::Engine(EngineError::InvalidTimestamp));
        }
        if self.world.active_campaign.is_some() {
            return Ok(());
        }
        let mut remaining = Vec::with_capacity(self.world.training_queue.len());
        let queue = std::mem::take(&mut self.world.training_queue);
        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        for item in queue {
            if item.completes_at <= now_unix_seconds {
                let has_facility = self.world.buildings.values().any(|building| {
                    building.owner == item.owner
                        && building.construction_complete_at == 0
                        && self.catalog.buildings.get(&building.definition_id).is_some_and(|facility| {
                            facility.min_level <= self.world.level
                                && facility.trains_unit_ids.contains(&item.definition_id)
                        })
                });
                if has_facility {
                    if let Some(def) = self.catalog.units.get(&item.definition_id) {
                        if let Some(spawn_pt) = find_clear_spawn_near(&self.world, item.spawn_position, def.domain) {
                            let id = self.world.next_instance_id;
                            self.world.next_instance_id = id.checked_add(1)
                                .ok_or(SessionError::Engine(EngineError::IdExhausted))?;
                            let hp = bonuses.scale_unit_hp(def.max_health);
                            self.world.units.insert(id, crate::UnitInstance {
                                instance_id: id,
                                definition_id: def.id,
                                position: spawn_pt,
                                health: hp,
                                target_building: None,
                                target_unit: None,
                                movement_target: None,
                                attack_cooldown: 0,
                                owner: item.owner,
                            });
                            if item.owner == PLAYER_SELF {
                                self.world.record_unit_trained(item.definition_id);
                            }
                            grant_experience(&mut self.world, def.experience_reward, &self.catalog.levels)?;
                            continue;
                        }
                    }
                }
            }
            remaining.push(item);
        }
        self.world.training_queue = remaining;
        Ok(())
    }

    pub fn save_json(&self) -> Result<String, SessionError> {
        crate::encode_save(&self.world).map_err(SessionError::Save)
    }

    pub fn snapshot_json(&mut self) -> Result<Vec<u8>, SessionError> {
        let now_unix_seconds = current_unix_seconds();
        self.complete_due_timers(now_unix_seconds)?;
        self.world.last_active_unix_seconds = now_unix_seconds;
        let constructing_buildings: Vec<ConstructionStatus> = self.world.buildings.values()
            .filter(|building| building.owner == PLAYER_SELF
                && building.construction_complete_at > now_unix_seconds)
            .map(|building| ConstructionStatus {
                instance_id: building.instance_id,
                remaining_seconds: building.construction_complete_at - now_unix_seconds,
                total_seconds: building.construction_complete_at
                    .saturating_sub(building.construction_started_at),
            })
            .collect();
        // Expose the same cooldown and finite-use rules as collect_building to
        // the host, so UI can show readiness without attempting a mutation.
        let bonuses = research::compute_research_bonuses(&self.world.completed_research);
        let collection_status: Vec<CollectionStatus> = self.world.buildings.values()
            .filter(|building| building.owner == PLAYER_SELF)
            .filter_map(|building| {
                let definition = self.catalog.buildings.get(&building.definition_id)?;
                let resource = definition.collect_resource?;
                if definition.collect_amount <= 0 { return None; }
                let remaining_collections = (definition.max_collects > 0)
                    .then_some(definition.max_collects.saturating_sub(building.collections_used));
                let cooldown = if building.last_collected_at > 0 {
                    building.last_collected_at.saturating_add(definition.activation_seconds)
                        .saturating_sub(now_unix_seconds)
                } else { 0 };
                let construction = building.construction_complete_at.saturating_sub(now_unix_seconds);
                let remaining_seconds = cooldown.max(construction);
                let amount = if resource != ResourceKind::Cash && bonuses.collection_bonus_pct > 0 {
                    bonuses.scale_collection(definition.collect_amount)
                } else {
                    definition.collect_amount
                };
                Some(CollectionStatus {
                    instance_id: building.instance_id,
                    resource,
                    amount,
                    remaining_seconds,
                    remaining_collections,
                    ready: remaining_seconds == 0 && remaining_collections != Some(0),
                })
            }).collect();
        let worker_instances: Vec<WorkerStatus> = self.world.units.values()
            .filter(|unit| unit.owner == PLAYER_SELF)
            .filter_map(|unit| {
                let definition = self.catalog.units.get(&unit.definition_id)?;
                definition.is_worker.then_some(WorkerStatus {
                    instance_id: unit.instance_id,
                    definition_id: definition.id,
                    owner: unit.owner,
                    is_harvester: definition.is_harvester,
                    assigned: self.world.worker_jobs.contains_key(&unit.instance_id),
                })
            })
            .collect();
        let worker_production_jobs: Vec<WorkerJobStatus> = self.world.worker_jobs.values()
            .filter(|job| job.owner == PLAYER_SELF)
            .map(|job| {
                let remaining_seconds = job.completes_at.saturating_sub(now_unix_seconds);
                WorkerJobStatus {
                    worker_instance_id: job.worker_instance_id,
                    building_instance_id: job.building_instance_id,
                    resource: job.resource,
                    amount: job.amount,
                    multiplier_milli: job.multiplier_milli,
                    started_at: job.started_at,
                    completes_at: job.completes_at,
                    remaining_seconds,
                    ready: remaining_seconds == 0,
                }
            }).collect();
        let items = build_render_scene_with_research(
            &self.world,
            &self.catalog.buildings,
            &self.catalog.units,
            bonuses,
        );
        let current_level = self.catalog.levels
            .get(self.world.level.saturating_sub(1) as usize);
        let next_level = self.catalog.levels.get(self.world.level as usize);
        let mut available_training_units: Vec<i64> = self.world.buildings.values()
            .filter(|building| building.owner == PLAYER_SELF)
            .filter(|building| building.construction_complete_at == 0)
            .filter_map(|building| self.catalog.buildings.get(&building.definition_id))
            .filter(|definition| definition.min_level <= self.world.level)
            .flat_map(|definition| definition.trains_unit_ids.iter().filter_map(|unit_id| {
                self.catalog.units.get(unit_id)
                    .filter(|unit| unit.min_level <= self.world.level)
                    .map(|_| *unit_id)
            }))
            .collect();
        available_training_units.sort_unstable();
        available_training_units.dedup();
        let unlocked_buildings: Vec<i64> = self.catalog.buildings.values()
            .filter(|definition| definition.min_level <= self.world.level)
            .map(|definition| definition.id)
            .collect();
        let placed_silos: Vec<SiloStatus> = self.world.buildings.values()
            .filter(|instance| instance.owner == PLAYER_SELF)
            .filter(|instance| instance.construction_complete_at == 0)
            .filter_map(|instance| {
                let definition = self.catalog.buildings.get(&instance.definition_id)?;
                if !definition.is_silo { return None; }
                Some(SiloStatus {
                    instance_id: instance.instance_id,
                    definition_id: definition.id,
                    population_value: definition.population,
                    required_level: definition.min_level,
                })
            })
            .collect();
        let mut relevant_inventory_item_ids: std::collections::BTreeSet<i64> =
            self.world.inventory.keys().copied().collect();
        for instance in self.world.buildings.values().filter(|instance| instance.owner == PLAYER_SELF) {
            if let Some(target_id) = self.catalog.buildings.get(&instance.definition_id)
                .and_then(|definition| definition.upgrade_to)
            {
                if let Some(target) = self.catalog.buildings.get(&target_id) {
                    relevant_inventory_item_ids.extend(
                        target.upgrade_inventory_requirements.keys().copied()
                    );
                }
            }
        }
        let inventory_item_names: std::collections::BTreeMap<i64, &str> =
            relevant_inventory_item_ids.into_iter().filter_map(|item_id| {
                self.catalog.inventory_items.get(&item_id)
                    .map(|definition| (item_id, definition.name.as_str()))
            }).collect();
        let upgrade_options: Vec<UpgradeOption<'_>> = self.world.buildings.values()
            .filter(|building| building.owner == PLAYER_SELF)
            .filter(|building| building.construction_complete_at == 0)
            .filter_map(|instance| {
                let source = self.catalog.buildings.get(&instance.definition_id)?;
                let target_id = source.upgrade_to?;
                let target = self.catalog.buildings.get(&target_id)?;
                Some(UpgradeOption {
                    source_instance_id: instance.instance_id,
                    source_definition_id: source.id,
                    target_definition_id: target.id,
                    target_name: target.name.as_str(),
                    target_min_level: target.min_level,
                    target_build_time_seconds: target.build_time_seconds,
                    target_cost: target.cost,
                    required_inventory_items: &target.upgrade_inventory_requirements,
                    unlocked: target.min_level <= self.world.level,
                    can_afford: self.world.resources.can_afford(target.cost),
                    has_required_inventory: target.upgrade_inventory_requirements.iter()
                        .all(|(item_id, required)| {
                            self.world.inventory.get(item_id).copied().unwrap_or(0) >= *required
                        }),
                    worker_assigned_to_source: self.world.worker_jobs.values()
                        .any(|job| job.building_instance_id == instance.instance_id),
                })
            })
            .collect();
        let population = calculate_population_snapshot(&self.world, &self.catalog);
        let effective_limits = calculate_effective_storage_limits(&self.world, &self.catalog);
        let training_queue: Vec<TrainingQueueEntry> = self.world.training_queue.iter()
            .map(|entry| TrainingQueueEntry {
                queue_id: entry.queue_id,
                definition_id: entry.definition_id,
                name: self.catalog.units.get(&entry.definition_id)
                    .map(|u| u.name.clone())
                    .unwrap_or_else(|| format!("Unit {}", entry.definition_id)),
                spawn_position: entry.spawn_position,
                remaining_seconds: entry.completes_at.saturating_sub(now_unix_seconds),
                total_seconds: entry.completes_at.saturating_sub(entry.started_at),
            })
            .collect();
        let has_dedicated_lab = self.world.buildings.values().any(|b| {
            b.owner == PLAYER_SELF
                && b.construction_complete_at == 0
                && b.definition_id == RESEARCH_LAB_DEFINITION_ID
        });
        let research_techs: Vec<ResearchTechStatus> = research::research_catalog().into_iter()
            .map(|tech| {
                let completed = self.world.completed_research.contains(&tech.id);
                let active_job = self.world.active_research.as_ref()
                    .filter(|job| job.tech_id == tech.id);
                let active = active_job.is_some();
                let remaining_seconds = active_job
                    .map(|job| job.completes_at.saturating_sub(now_unix_seconds))
                    .unwrap_or(0);
                let prereqs_met = tech.prerequisite_ids.iter()
                    .all(|req| self.world.completed_research.contains(req));
                let has_lab = self.world.buildings.values().any(|b| {
                    b.owner == PLAYER_SELF && b.construction_complete_at == 0
                        && (b.definition_id == RESEARCH_LAB_DEFINITION_ID
                            || (!tech.requires_dedicated_lab
                                && (b.definition_id == COMMAND_CENTER_DEFINITION_ID
                                    || b.definition_id == ACADEMY_DEFINITION_ID)))
                });
                let has_inv = tech.required_inventory.iter().all(|(id, req)| {
                    self.world.inventory.get(id).copied().unwrap_or(0) >= *req
                });
                let unlocked = !completed && prereqs_met && has_lab && self.world.level >= tech.min_level;
                let can_afford = self.world.resources.can_afford(tech.cost) && has_inv;
                ResearchTechStatus {
                    requires_dedicated_lab: tech.requires_dedicated_lab,
                    collection_bonus_pct: tech.collection_bonus_pct,
                    id: tech.id,
                    name: tech.name,
                    description: tech.description,
                    min_level: tech.min_level,
                    prerequisite_ids: tech.prerequisite_ids,
                    duration_seconds: tech.duration_seconds,
                    cost: tech.cost,
                    required_inventory: tech.required_inventory,
                    experience_reward: tech.experience_reward,
                    completed,
                    active,
                    remaining_seconds,
                    unlocked,
                    can_afford,
                }
            })
            .collect();
        let active_tech_id = self.world.active_research.as_ref().map(|j| j.tech_id.clone());
        let active_remaining_seconds = self.world.active_research.as_ref()
            .map(|j| j.completes_at.saturating_sub(now_unix_seconds))
            .unwrap_or(0);
        let campaigns: Vec<CampaignStageStatus> = campaign::campaign_catalog().into_iter()
            .map(|stage| CampaignStageStatus {
                unlocked: campaign::is_stage_unlocked(&stage, self.world.level, &self.world.completed_campaigns),
                completed: self.world.completed_campaigns.contains(&stage.id),
                reward_claimed: self.world.claimed_campaigns.contains(&stage.id),
                id: stage.id,
                title: stage.title,
                description: stage.description,
                min_level: stage.min_level,
                prerequisite_stage_id: stage.prerequisite_stage_id,
                reward_resources: stage.reward_resources,
                reward_experience: stage.reward_experience,
                map_width: stage.map_width,
                map_height: stage.map_height,
                enemy_building_count: stage.enemy_buildings.len(),
                enemy_unit_count: stage.enemy_units.len(),
            })
            .collect();
        let active_campaign = self.world.active_campaign.as_ref().map(|active| {
            let title = campaign::find_campaign_stage(active.stage_id)
                .map(|s| s.title)
                .unwrap_or_else(|| format!("Stage {}", active.stage_id));
            let outcome = match active.outcome {
                CampaignBattleOutcome::Ongoing => "ongoing",
                CampaignBattleOutcome::Victory => "victory",
                CampaignBattleOutcome::Defeat => "defeat",
            };
            ActiveCampaignSnapshot {
                stage_id: active.stage_id,
                title,
                outcome,
                enemy_buildings_left: self.world.buildings.values().filter(|b| b.owner == PLAYER_ENEMY).count(),
                enemy_units_left: self.world.units.values().filter(|u| u.owner == PLAYER_ENEMY).count(),
                player_units_left: self.world.units.values().filter(|u| u.owner == PLAYER_SELF).count(),
            }
        });
        let goals: Vec<GoalStatus> = self.catalog.goals.iter()
            .map(|goal| {
                let eval = evaluate_goal_progress(&self.world, &self.catalog, goal);
                GoalStatus {
                    id: goal.id,
                    title: goal.title.clone(),
                    hint: goal.hint.clone(),
                    description: goal.description.clone(),
                    reward: goal.reward,
                    claimed: self.world.claimed_goals.contains(&goal.id),
                    progress: eval.progress,
                    target: eval.target,
                    completed: eval.completed,
                }
            })
            .collect();
        let offline_summary = OfflineSummarySnapshot {
            elapsed_seconds: self.offline_elapsed_seconds,
            completed_constructions: self.offline_completed_constructions,
            completed_training: self.offline_completed_training,
            completed_research: self.offline_completed_research.clone(),
        };
        let world_checksum = format!("{:016x}", self.world_checksum());

        let snapshot = SessionSnapshot {
            schema_version: 12,
            command_seq: self.world.command_seq,
            empire_name: self.world.empire_name.as_str(),
            tick: self.world.tick,
            width: self.world.width,
            height: self.world.height,
            resources: self.world.resources,
            experience: self.world.experience,
            level: self.world.level,
            level_name: current_level.map(|level| level.name.as_str()).unwrap_or("Unknown"),
            experience_to_next_level: next_level.map(|level| {
                level.experience_required.saturating_sub(self.world.experience)
            }),
            available_training_units: &available_training_units,
            unlocked_buildings: &unlocked_buildings,
            constructing_buildings: &constructing_buildings,
            collection_status: &collection_status,
            worker_instances: &worker_instances,
            worker_production_jobs: &worker_production_jobs,
            production_options: &self.catalog.production.options,
            inventory: &self.world.inventory,
            inventory_item_names: &inventory_item_names,
            population,
            upgrade_options: &upgrade_options,
            storage: StorageSnapshot {
                base_resource_limits: self.catalog.storage.base_resource_limits.clone(),
                limit_per_level_silo: self.catalog.storage.limit_per_level_silo,
                depot_limits: &self.catalog.storage.depot_limits,
                placed_silos: &placed_silos,
                effective_limits,
                caps_active: self.world.storage_caps_active,
            },
            training_queue,
            research: ResearchSnapshot {
                bonuses,
                has_dedicated_lab,
                active_tech_id,
                active_remaining_seconds,
                techs: research_techs,
            },
            campaigns,
            active_campaign,
            goals,
            quest_statistics: QuestStatisticsSnapshot {
                lifetime_collected_resources: self.world.lifetime_collected_resources,
                lifetime_collection_events: self.world.lifetime_collection_events,
                lifetime_units_trained: self.world.lifetime_units_trained.values()
                    .copied().fold(0_u64, u64::saturating_add),
                lifetime_expansions_bought: self.world.lifetime_expansions_bought,
                lifetime_group_move_orders: self.world.lifetime_group_move_orders,
                lifetime_trees_harvested: self.world.lifetime_trees_harvested,
                enemy_buildings_destroyed: self.world.enemy_buildings_destroyed,
                enemy_units_defeated: self.world.enemy_units_defeated,
                trolls_defeated: self.world.trolls_defeated,
            },
            offline_summary,
            world_checksum,
            items: &items,
            combat_events: &self.last_combat_events,
        };
        serde_json::to_vec(&snapshot).map_err(SessionError::SnapshotJson)
    }

    /// Return source catalogue definitions separately from the frequently refreshed world snapshot.
    /// Android loads this once to populate the complete build/training palettes.
    pub fn catalog_json(&self) -> Result<Vec<u8>, SessionError> {
        let buildings = self.catalog.buildings.values()
            .map(|definition| BuildingCatalogEntry {
                id: definition.id,
                name: definition.name.as_str(),
                min_level: definition.min_level,
                in_store: definition.in_store,
                category_id: definition.category_id,
                category_name: self.catalog.building_categories
                    .get(&definition.category_id).map(|category| category.name.as_str())
                    .unwrap_or(""),
                subcategory_id: definition.subcategory_id,
                subcategory_name: self.catalog.building_categories
                    .get(&definition.category_id)
                    .and_then(|category| category.subcategories.get(&definition.subcategory_id))
                    .map(String::as_str).unwrap_or(""),
                display_order: definition.display_order,
                width: definition.width,
                height: definition.height,
                cost: definition.cost,
                sprite_key: definition.sprite_key.as_str(),
                attack_damage: definition.attack_damage,
                attack_range: definition.attack_range,
            }).collect();
        let units = self.catalog.units.values()
            .map(|definition| UnitCatalogEntry {
                id: definition.id,
                name: definition.name.as_str(),
                min_level: definition.min_level,
                population: definition.population,
                damage: definition.damage,
                attack_range: definition.attack_range,
                move_per_tick: definition.move_per_tick,
                cost: definition.cost,
                sprite_key: definition.sprite_key.as_str(),
                domain: definition.domain.ffi_code(),
            }).collect();
        let inventory_items = self.catalog.inventory_items.values()
            .map(|definition| InventoryCatalogEntry {
                id: definition.id,
                name: definition.name.as_str(),
                cash_price: definition.cash_price,
                droppable: definition.droppable,
                drop_rate: definition.drop_rate,
                drops_from: definition.drops_from,
                description: definition.description.as_str(),
            }).collect();
        let goals = self.catalog.goals.iter()
            .map(|goal| GoalCatalogEntry {
                id: goal.id,
                title: goal.title.as_str(),
                hint: goal.hint.as_str(),
                description: goal.description.as_str(),
                reward: goal.reward,
            }).collect();
        serde_json::to_vec(&NativeCatalogSnapshot {
            schema_version: 1,
            buildings,
            units,
            inventory_items,
            goals,
        }).map_err(SessionError::SnapshotJson)
    }

    pub fn tick(&self) -> u64 { self.world.tick }
}

fn calculate_effective_storage_limits(
    world: &World,
    catalog: &NativeCatalog,
) -> ResourceBundle {
    let mut limits = catalog.storage.base_resource_limits;
    for building in world.buildings.values()
        .filter(|b| b.owner == PLAYER_SELF && b.construction_complete_at == 0)
    {
        if let Some(def) = catalog.buildings.get(&building.definition_id) {
            if def.is_silo && def.population > 0 {
                let scale = 1.0 + catalog.storage.limit_per_level_silo * (building.level.saturating_sub(1) as f64);
                let bonus = ((def.population as f64) * scale).round() as i64;
                limits.gold = limits.gold.saturating_add(bonus);
                limits.wood = limits.wood.saturating_add(bonus);
                limits.oil = limits.oil.saturating_add(bonus);
                limits.steel = limits.steel.saturating_add(bonus);
            }
        }
    }
    limits
}

struct GoalEvaluation {
    progress: u64,
    target: u64,
    completed: bool,
}

fn first_u64_in_text(text: &str) -> Option<u64> {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

fn count_owned_buildings_matching(
    world: &World,
    catalog: &NativeCatalog,
    predicate: impl Fn(&crate::BuildingDefinition) -> bool,
) -> u64 {
    world.buildings.values()
        .filter(|building| building.owner == PLAYER_SELF && building.construction_complete_at == 0)
        .filter(|building| catalog.buildings.get(&building.definition_id).is_some_and(&predicate))
        .count() as u64
}

fn count_trained_units_matching(
    world: &World,
    catalog: &NativeCatalog,
    predicate: impl Fn(&crate::UnitDefinition) -> bool,
) -> u64 {
    world.lifetime_units_trained.iter()
        .filter(|(definition_id, _)| {
            catalog.units.get(definition_id).is_some_and(&predicate)
        })
        .map(|(_, count)| *count)
        .sum()
}

fn count_owned_collected_buildings_matching(
    world: &World,
    catalog: &NativeCatalog,
    predicate: impl Fn(&crate::BuildingDefinition) -> bool,
) -> u64 {
    world.buildings.values()
        .filter(|building| {
            building.owner == PLAYER_SELF
                && building.construction_complete_at == 0
                && building.collections_used > 0
        })
        .filter(|building| catalog.buildings.get(&building.definition_id).is_some_and(&predicate))
        .count() as u64
}

fn count_workers_assigned_to_matching_buildings(
    world: &World,
    catalog: &NativeCatalog,
    predicate: impl Fn(&crate::BuildingDefinition) -> bool,
) -> u64 {
    world.worker_jobs.values()
        .filter(|job| job.owner == PLAYER_SELF)
        .filter(|job| {
            world.buildings.get(&job.building_instance_id).is_some_and(|building| {
                building.owner == PLAYER_SELF
                    && building.construction_complete_at == 0
                    && catalog.buildings.get(&building.definition_id).is_some_and(&predicate)
            })
        })
        .count() as u64
}

fn evaluate_goal_progress(
    world: &World,
    catalog: &NativeCatalog,
    goal: &crate::catalog::GoalDefinition,
) -> GoalEvaluation {
    // The old catalogue descriptions often mention unrelated example values ("repeat 3 times",
    // button names, or resource tips). Only the title defines the target quantity.
    let title = goal.title.to_ascii_lowercase();
    let target = first_u64_in_text(&title).unwrap_or(1).max(1);

    // These metrics intentionally map only to state that the native single-player engine can
    // observe authoritatively. Social/legacy objectives without local mechanics remain at zero;
    // they must never become claimable because a generic keyword happened to match a building.
    let progress = match goal.id {
        // Build/own only definitions explicitly marked as farms in source properties.
        1 | 6 | 18 | 45 | 57 | 69 | 84 => count_owned_buildings_matching(
            world, catalog, |definition| definition.is_farm
        ),
        // Build houses and reach the original population milestones.
        7 | 19 => count_owned_buildings_matching(
            world, catalog, |definition| {
                definition.grants_population && definition.subcategory_id == 111
            }
        ),
        37 | 46 | 58 | 70 | 85 => calculate_population_snapshot(world, catalog).used,
        // Workers, farm assignments, and trainable units.
        2 => world.lifetime_units_trained.get(&1001).copied().unwrap_or(0),
        3 => count_workers_assigned_to_matching_buildings(
            world, catalog, |definition| definition.is_farm
        ),
        // The preserved basic Academy I is the source facility for the starter soldier.
        8 => count_owned_buildings_matching(
            world, catalog, |definition| definition.trains_unit_ids.contains(&1007)
        ),
        9 => count_trained_units_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("spear")
        }),
        22 => count_owned_buildings_matching(world, catalog, |building| {
            building.trains_unit_ids.iter().any(|unit_id| {
                catalog.units.get(unit_id).is_some_and(|unit| {
                    unit.name.to_ascii_lowercase().contains("archer") && !unit.is_armored
                })
            })
        }),
        23 => count_trained_units_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("archer") && !definition.is_armored
        }),
        // Source-specific collection and production objectives.
        // Count distinct collected farm buildings, not repeated taps on a single field.
        4 | 36 => count_owned_collected_buildings_matching(
            world, catalog, |definition| definition.is_farm
        ),
        // Goal 17 is for a sheep ranch, which is absent from the preserved catalogue.
        17 => 0,
        // Historical permanent map plots beyond the four starter plots satisfy expansion milestones.
        43 | 53 | 65 | 78 | 89 => world.lifetime_expansions_bought,
        // A completed atomic multi-unit move command satisfies the original group movement goal.
        29 => world.lifetime_group_move_orders,
        // Empire naming is a local single-player action with persisted world state.
        31 => if world.empire_name.trim().is_empty() { 0 } else { 1 },
        // The preserved 1.5.4 catalogue has no Gold Mine/Gold Vein entity.
        // Ordinary building gold collection must not satisfy vein-mining objectives.
        12 | 38 | 49 | 61 | 73 => 0,
        5 | 32 | 44 | 55 | 67 | 80 => world.lifetime_trees_harvested,
        20 => count_owned_buildings_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("gold mine")
                && definition.collect_amount > 0
        }),
        21 => count_workers_assigned_to_matching_buildings(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("gold mine")
                && definition.collect_amount > 0
        }),
        // Structures with reliable preserved catalogue classifications.
        28 => count_owned_buildings_matching(
            world, catalog, |definition| definition.is_decoration
        ),
        // The source Cow Farm is a collectable field, not a ranch that stores captured cows.
        34 => 0,
        13 | 24 | 30 | 39 | 48 | 60 | 72 | 86 => world.trolls_defeated,
        26 | 40 | 50 | 62 | 74 | 87 => world.enemy_buildings_destroyed,
        54 | 66 | 79 | 90 => count_owned_buildings_matching(
            world, catalog, |definition| definition.is_wonder
        ),
        76 => count_owned_buildings_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("blacksmith")
        }),
        81 => count_owned_buildings_matching(
            world, catalog, |definition| definition.subcategory_id == 132
        ),
        // Exact-name structures are supported only if they exist in the current patched catalogue.
        10 => count_owned_buildings_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("mill")
        }),
        27 => count_owned_buildings_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("stable")
        }),
        88 => count_owned_buildings_matching(world, catalog, |definition| {
            definition.name.to_ascii_lowercase().contains("university")
        }),
        // Objectives such as visiting friends, map expansion, animal capture, market trades,
        // and stone extraction have no authoritative local event/state in this offline slice yet.
        // The current 1.5.4 catalogue has no Troll unit or Gold Mine definition, so those source-era
        // goals correctly remain unavailable without inventing substitutes.
        _ => 0,
    };

    GoalEvaluation {
        progress: progress.min(target),
        target,
        completed: progress >= target && progress > 0,
    }
}

fn is_campaign_deploy_cell_clear(
    world: &World,
    pos: GridPoint,
    domain: UnitDomain,
) -> bool {
    if pos.x < 0 || pos.y < 0 || pos.x >= world.width as i32 || pos.y >= world.height as i32 {
        return false;
    }
    let blocked_building = domain != UnitDomain::Air
        && world.buildings.values().any(|b| {
            pos.x >= b.position.x && pos.y >= b.position.y
                && pos.x < b.position.x + b.footprint_width as i32
                && pos.y < b.position.y + b.footprint_height as i32
        });
    let blocked_unit = world.units.values().any(|u| {
        u.position == pos || u.movement_target == Some(pos)
    });
    !blocked_building && !blocked_unit
}

fn find_clear_spawn_near(
    world: &World,
    origin: GridPoint,
    domain: UnitDomain,
) -> Option<GridPoint> {
    let is_clear = |p: GridPoint| -> bool {
        if p.x < 0 || p.y < 0 || p.x >= world.width as i32 || p.y >= world.height as i32 {
            return false;
        }
        let blocked_building = domain != UnitDomain::Air
            && world.buildings.values().any(|b| {
                p.x >= b.position.x && p.y >= b.position.y
                    && p.x < b.position.x + b.footprint_width as i32
                    && p.y < b.position.y + b.footprint_height as i32
            });
        let blocked_unit = world.units.values().any(|u| {
            u.position == p || u.movement_target == Some(p)
        });
        !blocked_building && !blocked_unit
    };
    if is_clear(origin) {
        return Some(origin);
    }
    for radius in 1..=6_i32 {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let pt = GridPoint { x: origin.x + dx, y: origin.y + dy };
                if is_clear(pt) {
                    return Some(pt);
                }
            }
        }
    }
    None
}

fn validate_inventory_state(
    world: &World,
    catalog: &NativeCatalog,
) -> Result<(), SessionError> {
    for item_id in world.inventory.keys() {
        if !catalog.inventory_items.contains_key(item_id) {
            return Err(SessionError::InvalidInventoryState(*item_id));
        }
    }
    Ok(())
}

fn calculate_population_snapshot(
    world: &World,
    catalog: &NativeCatalog,
) -> PopulationSnapshot {
    let mut population = PopulationSnapshot {
        used: 0,
        base_allowance: catalog.start_max_population as u64,
        housing_capacity: 0,
        raised_cap_bonus: 0,
        per_level_allowance: catalog.max_population_per_level as u64 * world.level as u64,
        maximum_cap: catalog.max_population_cap as u64,
        estimated_capacity: 0,
        estimated_available: 0,
    };
    for building in world.buildings.values()
        .filter(|building| building.owner == PLAYER_SELF)
        .filter(|building| building.construction_complete_at == 0)
    {
        if let Some(definition) = catalog.buildings.get(&building.definition_id) {
            if definition.grants_population {
                population.housing_capacity =
                    population.housing_capacity.saturating_add(definition.population);
            }
            if definition.raises_population_cap {
                population.raised_cap_bonus =
                    population.raised_cap_bonus.saturating_add(definition.population);
            }
        }
    }
    for unit in world.units.values().filter(|unit| unit.owner == PLAYER_SELF) {
        if let Some(definition) = catalog.units.get(&unit.definition_id) {
            population.used = population.used.saturating_add(definition.population as u64);
        }
    }
    let uncapped_capacity = population.base_allowance
        .saturating_add(population.housing_capacity)
        .saturating_add(population.raised_cap_bonus)
        .saturating_add(population.per_level_allowance);
    population.estimated_capacity = if population.maximum_cap > 0 {
        uncapped_capacity.min(population.maximum_cap)
    } else {
        uncapped_capacity
    };
    population.estimated_available =
        population.estimated_capacity.saturating_sub(population.used);
    population
}

fn validate_worker_production_state(
    world: &World,
    catalog: &NativeCatalog,
) -> Result<(), SessionError> {
    let mut jobs_per_building: std::collections::BTreeMap<u64, usize> =
        std::collections::BTreeMap::new();
    for (worker_id, job) in &world.worker_jobs {
        let worker = world.units.get(worker_id)
            .ok_or(SessionError::InvalidWorkerProductionState(*worker_id))?;
        let worker_definition = catalog.units.get(&worker.definition_id)
            .ok_or(SessionError::InvalidWorkerProductionState(*worker_id))?;
        let building = world.buildings.get(&job.building_instance_id)
            .ok_or(SessionError::InvalidWorkerProductionState(*worker_id))?;
        let building_definition = catalog.buildings.get(&building.definition_id)
            .ok_or(SessionError::InvalidWorkerProductionState(*worker_id))?;
        let shift_seconds = job.completes_at.checked_sub(job.started_at);
        let schedule_matches = catalog.production.options.iter().any(|option| {
            Some(option.duration_seconds) == shift_seconds
                && option.multiplier_milli == job.multiplier_milli
        });
        let expected_amount = building_definition.collect_amount
            .checked_mul(job.multiplier_milli as i64)
            .map(|amount| amount / 1_000);
        if *worker_id != job.worker_instance_id
            || job.started_at == 0
            || job.completes_at <= job.started_at
            || !worker_definition.is_worker
            || !worker_definition.is_harvester
            || worker.owner != job.owner
            || worker.target_building.is_some()
            || worker.movement_target.is_some()
            || building.owner != job.owner
            || building.construction_complete_at > job.started_at
            || building_definition.unit_capacity == 0
            || building_definition.collect_resource != Some(job.resource)
            || building_definition.collect_amount <= 0
            || expected_amount != Some(job.amount)
            || !schedule_matches
        {
            return Err(SessionError::InvalidWorkerProductionState(*worker_id));
        }
        *jobs_per_building.entry(job.building_instance_id).or_default() += 1;
    }
    for (building_id, assigned) in jobs_per_building {
        let building = world.buildings.get(&building_id)
            .ok_or(SessionError::InvalidWorkerProductionState(0))?;
        let definition = catalog.buildings.get(&building.definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        if assigned > definition.unit_capacity as usize {
            return Err(SessionError::InvalidWorkerProductionState(0));
        }
    }
    Ok(())
}

fn current_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn grant_experience(
    world: &mut World,
    amount: u64,
    levels: &[LevelDefinition],
) -> Result<(), SessionError> {
    world.experience = world.experience.checked_add(amount)
        .ok_or(SessionError::Engine(EngineError::ExperienceOverflow))?;
    advance_level_progression(world, levels)
}

fn advance_level_progression(
    world: &mut World,
    levels: &[LevelDefinition],
) -> Result<(), SessionError> {
    if levels.is_empty() {
        return Ok(());
    }
    if world.level == 0 || world.level as usize > levels.len() {
        return Err(SessionError::InvalidLevelState(world.level));
    }

    // The catalogue is ordered by level; crossing a threshold grants that
    // level's original reward exactly once because the current level is saved.
    while let Some(next_level) = levels.get(world.level as usize) {
        if world.experience < next_level.experience_required {
            break;
        }
        if next_level.reward_amount > 0 {
            if let Some(resource) = next_level.reward_resource {
                world.resources = world.resources
                    .checked_add_collection(resource, next_level.reward_amount)
                    .ok_or(SessionError::Engine(EngineError::ResourceOverflow))?;
            }
        }
        world.level = next_level.number;
    }
    Ok(())
}

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn catalog_json_exposes_complete_store_entries_and_unit_source_data() {
            let session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let catalog: serde_json::Value =
                serde_json::from_slice(&session.catalog_json().unwrap()).unwrap();
            assert_eq!(catalog["schema_version"], 1);

            let buildings = catalog["buildings"].as_array().unwrap();
            let house = buildings.iter().find(|entry| entry["id"] == 1).unwrap();
            assert_eq!(house["in_store"], true);
            assert_eq!(house["category_id"], 1);
            assert_eq!(house["category_name"], "Village");
            assert_eq!(house["subcategory_id"], 11);
            assert_eq!(house["subcategory_name"], "Houses");
            assert_eq!(house["display_order"], 10);
            let command_center = buildings.iter()
                .find(|entry| entry["id"] == 26).unwrap();
            assert_eq!(command_center["in_store"], false);

            let units = catalog["units"].as_array().unwrap();
            let worker = units.iter().find(|entry| entry["id"] == 1001).unwrap();
            assert_eq!(worker["name"], "Worker I");
            assert_eq!(worker["population"], 1);
            assert_eq!(worker["sprite_key"], "sprites/1001_worker_m.swf");

            let inventory_items = catalog["inventory_items"].as_array().unwrap();
            assert_eq!(inventory_items.len(), 90);
            let wood = inventory_items.iter().find(|entry| entry["id"] == 2).unwrap();
            assert_eq!(wood["name"], "Wood");
            assert_eq!(wood["cash_price"], 2);
            assert_eq!(wood["droppable"], false);
            assert_eq!(wood["description"], "You can get this item as a gift from your friends");
        }

        #[test]
        fn player_cannot_buy_seed_only_buildings_outside_the_original_store() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let starting_resources = session.world.resources;
            let result = session.place_building_at(
                26, GridPoint { x: 4, y: 4 }, 0, 1_700_000_000,
            );
            assert!(matches!(
                result,
                Err(SessionError::Engine(EngineError::BuildingNotPurchasable))
            ));
            assert!(session.world.buildings.is_empty());
            assert_eq!(session.world.resources, starting_resources);
        }

        #[test]
        fn population_estimate_includes_starting_allowance_and_applies_source_cap() {
            let mut session = NativeSession::new(30, 30, rich_resources()).unwrap();
            session.world.level = 11;
            for row in 0..10 {
                for column in 0..10 {
                    session.seed_building(
                        1,
                        GridPoint {
                            x: column * 3,
                            y: row * 3,
                        },
                        0,
                    ).unwrap();
                }
            }
            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["population"]["base_allowance"], 20);
            assert_eq!(snapshot["population"]["housing_capacity"], 300);
            assert_eq!(snapshot["population"]["per_level_allowance"], 33);
            assert_eq!(snapshot["population"]["maximum_cap"], 175);
            assert_eq!(snapshot["population"]["estimated_capacity"], 175);
        }

        fn rich_resources() -> ResourceBundle {
            ResourceBundle {
                gold: 1_000_000,
                cash: 1_000_000,
                wood: 1_000_000,
                oil: 1_000_000,
                steel: 1_000_000,
            }
        }

        #[test]
        fn upgrade_consumes_exact_source_inventory_and_preserves_instance_identity() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.world.level = 11;
            let building_id = session.seed_building(
                2, GridPoint { x: 2, y: 2 }, 0,
            ).unwrap();
            session.add_inventory_item(2, 1).unwrap();
            session.add_inventory_item(17, 2).unwrap();

            let target_id = session.upgrade_building_at(building_id, 1_700_000_000).unwrap();
            assert_eq!(target_id, 6);
            let upgraded = &session.world.buildings[&building_id];
            assert_eq!(upgraded.definition_id, 6);
            assert_eq!(upgraded.position, GridPoint { x: 2, y: 2 });
            assert_eq!(upgraded.construction_complete_at, 1_700_001_800);
            assert!(!session.world.inventory.contains_key(&2));
            assert!(!session.world.inventory.contains_key(&17));

            let save = session.save_json().unwrap();
            let restored = NativeSession::from_save(&save).unwrap();
            assert_eq!(restored.world.buildings[&building_id].definition_id, 6);
        }

        #[test]
        fn inventory_grants_and_consumption_are_checked_and_remove_empty_stacks() {
            let mut session = NativeSession::new(8, 8, rich_resources()).unwrap();
            session.add_inventory_item(17, 2).unwrap();
            session.remove_inventory_item(17, 1).unwrap();
            assert_eq!(session.world.inventory.get(&17), Some(&1));
            session.remove_inventory_item(17, 1).unwrap();
            assert!(!session.world.inventory.contains_key(&17));
            assert!(matches!(
                session.remove_inventory_item(17, 1),
                Err(SessionError::Engine(EngineError::InventoryItemMissing))
            ));
            assert!(matches!(
                session.add_inventory_item(17, 0),
                Err(SessionError::Engine(EngineError::InvalidInventoryItem))
            ));
        }

        #[test]
        fn snapshot_reports_inventory_and_upgrade_readiness_separately() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.world.level = 11;
            session.seed_building(2, GridPoint { x: 2, y: 2 }, 0).unwrap();
            session.seed_building(1, GridPoint { x: 7, y: 7 }, 0).unwrap();
            session.add_inventory_item(2, 1).unwrap();
            session.add_inventory_item(17, 2).unwrap();

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["schema_version"], 12);
            assert_eq!(snapshot["inventory"]["2"], 1);
            assert_eq!(snapshot["inventory"]["17"], 2);
            assert_eq!(snapshot["inventory_item_names"]["2"], "Wood");
            assert_eq!(snapshot["inventory_item_names"]["17"], "Plank");
            assert_eq!(snapshot["population"]["base_allowance"], 20);
            assert_eq!(snapshot["population"]["housing_capacity"], 3);
            assert_eq!(snapshot["population"]["per_level_allowance"], 33);
            assert_eq!(snapshot["population"]["maximum_cap"], 175);
            assert_eq!(snapshot["population"]["estimated_capacity"], 56);
            let option = &snapshot["upgrade_options"][0];
            assert_eq!(option["source_definition_id"], 2);
            assert_eq!(option["target_definition_id"], 6);
            assert_eq!(option["unlocked"], true);
            assert_eq!(option["can_afford"], true);
            assert_eq!(option["has_required_inventory"], true);
            assert_eq!(option["worker_assigned_to_source"], false);
        }

        #[test]
        fn non_player_buildings_cannot_be_moved_collected_or_upgraded() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.world.level = 11;
            let enemy_building = session.seed_building_for_owner(
                2, GridPoint { x: 2, y: 2 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            let resources_before = session.world.resources;

            assert!(matches!(
                session.move_building(enemy_building, GridPoint { x: 5, y: 5 }),
                Err(SessionError::Engine(EngineError::BuildingNotOwned))
            ));
            assert!(matches!(
                session.collect_building(enemy_building, 1_700_000_000),
                Err(SessionError::Engine(EngineError::BuildingNotOwned))
            ));
            assert!(matches!(
                session.upgrade_building_at(enemy_building, 1_700_000_000),
                Err(SessionError::Engine(EngineError::BuildingNotOwned))
            ));
            assert_eq!(session.world.resources, resources_before);
            assert_eq!(session.world.buildings[&enemy_building].position,
                       GridPoint { x: 2, y: 2 });
            assert_eq!(session.world.buildings[&enemy_building].definition_id, 2);
        }

        #[test]
        fn player_orders_cannot_control_enemy_units_or_attack_friendly_buildings() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let player_building = session.seed_building_for_owner(
                1, GridPoint { x: 10, y: 10 }, 0, crate::PLAYER_SELF,
            ).unwrap();
            let enemy_building = session.seed_building_for_owner(
                1, GridPoint { x: 15, y: 15 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            let enemy_unit = session.seed_unit(
                1002, GridPoint { x: 0, y: 0 }, crate::PLAYER_ENEMY,
            ).unwrap();
            let player_unit = session.seed_unit(
                1002, GridPoint { x: 0, y: 5 }, crate::PLAYER_SELF,
            ).unwrap();

            assert!(matches!(
                session.order_unit_move(enemy_unit, GridPoint { x: 2, y: 2 }),
                Err(SessionError::Engine(EngineError::UnitNotOwned))
            ));
            assert!(matches!(
                session.order_unit_attack(enemy_unit, player_building),
                Err(SessionError::Engine(EngineError::UnitNotOwned))
            ));
            assert!(matches!(
                session.order_unit_attack(player_unit, player_building),
                Err(SessionError::Engine(EngineError::FriendlyTarget))
            ));

            assert_eq!(session.world.units[&enemy_unit].movement_target, None);
            assert_eq!(session.world.units[&enemy_unit].target_building, None);
            assert_eq!(session.world.units[&player_unit].target_building, None);
            session.order_unit_attack(player_unit, enemy_building).unwrap();
            assert_eq!(
                session.world.units[&player_unit].target_building,
                Some(enemy_building)
            );
        }

        #[test]
        fn worker_production_and_training_cannot_use_enemy_buildings() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let enemy_depot = session.seed_building_for_owner(
                2, GridPoint { x: 2, y: 2 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            let worker = session.seed_unit(
                1001, GridPoint { x: 0, y: 0 }, crate::PLAYER_SELF,
            ).unwrap();

            assert!(matches!(
                session.assign_worker(worker, enemy_depot, crate::PLAYER_SELF, 0, 1_700_000_000),
                Err(SessionError::Engine(EngineError::BuildingNotOwned))
            ));

            session.seed_building_for_owner(
                30, GridPoint { x: 8, y: 2 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            assert!(matches!(
                session.train_unit(1007, GridPoint { x: 10, y: 10 },
                                   crate::PLAYER_SELF, 1_700_000_001),
                Err(SessionError::TrainingFacilityMissing(1007))
            ));
            assert!(matches!(
                session.train_unit(1007, GridPoint { x: 10, y: 10 },
                                   crate::PLAYER_ENEMY, 1_700_000_001),
                Err(SessionError::Engine(EngineError::InvalidOwner))
            ));
            assert!(matches!(
                session.assign_worker(worker, enemy_depot, crate::PLAYER_ENEMY, 0, 1_700_000_002),
                Err(SessionError::Engine(EngineError::InvalidOwner))
            ));
        }

        #[test]
        fn player_snapshots_exclude_enemy_and_neutral_storage_and_training() {
            let mut session = NativeSession::new(30, 30, rich_resources()).unwrap();
            session.seed_building_for_owner(
                30, GridPoint { x: 1, y: 1 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            session.seed_building_for_owner(
                932, GridPoint { x: 10, y: 1 }, 0, crate::PLAYER_ENEMY,
            ).unwrap();
            session.seed_building_for_owner(
                941, GridPoint { x: 20, y: 1 }, 0, crate::PLAYER_NEUTRAL,
            ).unwrap();

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert!(snapshot["available_training_units"].as_array().unwrap().is_empty());
            assert!(snapshot["storage"]["placed_silos"].as_array().unwrap().is_empty());
            assert!(snapshot["collection_status"].as_array().unwrap().is_empty());
            let items = snapshot["items"].as_array().unwrap();
            assert!(items.iter().any(|item| item["owner"] == crate::PLAYER_ENEMY));
            assert!(items.iter().any(|item| item["owner"] == crate::PLAYER_NEUTRAL));
        }

        #[test]
        fn seed_building_rejects_unknown_original_owner_ids() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            assert!(matches!(
                session.seed_building_for_owner(
                    1, GridPoint { x: 2, y: 2 }, 0, crate::PLAYER_NEUTRAL + 1,
                ),
                Err(SessionError::Engine(EngineError::InvalidOwner))
            ));
        }

        #[test]
        fn worker_shift_persists_until_claim_and_credits_the_depot_resource() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let factory_id = session.seed_building(
                2, GridPoint { x: 2, y: 2 }, 0,
            ).unwrap();
            let worker_id = session.seed_unit(
                1001, GridPoint { x: 0, y: 0 }, 1,
            ).unwrap();
            let started_at = 1_700_000_000_u64;

            session.assign_worker(worker_id, factory_id, 1, 0, started_at).unwrap();
            let second_worker_id = session.seed_unit(
                1001, GridPoint { x: 1, y: 0 }, 1,
            ).unwrap();
            assert!(matches!(
                session.assign_worker(second_worker_id, factory_id, 1, 0, started_at),
                Err(SessionError::Engine(EngineError::ProductionCapacityReached))
            ));
            assert!(matches!(
                session.order_unit_move(worker_id, GridPoint { x: 3, y: 0 }),
                Err(SessionError::Engine(EngineError::WorkerAlreadyAssigned))
            ));
            assert!(matches!(
                session.claim_worker_production(worker_id, started_at + 299),
                Err(SessionError::Engine(EngineError::ProductionNotReady {
                    remaining_seconds: 1,
                }))
            ));

            let save = session.save_json().unwrap();
            let mut restored = NativeSession::from_save(&save).unwrap();
            let snapshot: serde_json::Value =
                serde_json::from_slice(&restored.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["worker_production_jobs"].as_array().unwrap().len(), 1);
            assert_eq!(snapshot["worker_production_jobs"][0]["ready"], false);

            let claimed = restored.claim_worker_production(worker_id, started_at + 300).unwrap();
            assert_eq!(claimed.amount, 37);
            assert_eq!(claimed.resource, crate::ResourceKind::Wood);
            assert_eq!(claimed.building_instance_id, factory_id);
            assert_eq!(restored.world.resources.wood, 1_000_037);
            assert_eq!(restored.world.lifetime_collected_resources.wood, 37);
            assert_eq!(restored.world.lifetime_collection_events.wood, 1);
            assert!(!restored.world.worker_jobs.contains_key(&worker_id));
        }

        #[test]
        fn worker_shift_reward_requires_live_worker_and_production_building() {
            let started_at = 1_700_000_000_u64;

            let mut missing_factory = NativeSession::new(20, 20, rich_resources()).unwrap();
            let factory = missing_factory.seed_building(
                2, GridPoint { x: 2, y: 2 }, 0,
            ).unwrap();
            let worker = missing_factory.seed_unit(
                1001, GridPoint { x: 0, y: 0 }, PLAYER_SELF,
            ).unwrap();
            missing_factory.assign_worker(
                worker, factory, PLAYER_SELF, 0, started_at,
            ).unwrap();
            let factory_resources = missing_factory.world.resources;
            missing_factory.world.buildings.remove(&factory);
            assert!(matches!(
                missing_factory.claim_worker_production(worker, started_at + 300),
                Err(SessionError::Engine(EngineError::BuildingMissing))
            ));
            assert_eq!(missing_factory.world.resources, factory_resources);
            assert!(missing_factory.world.worker_jobs.contains_key(&worker));

            let mut missing_worker = NativeSession::new(20, 20, rich_resources()).unwrap();
            let factory = missing_worker.seed_building(
                2, GridPoint { x: 2, y: 2 }, 0,
            ).unwrap();
            let worker = missing_worker.seed_unit(
                1001, GridPoint { x: 0, y: 0 }, PLAYER_SELF,
            ).unwrap();
            missing_worker.assign_worker(
                worker, factory, PLAYER_SELF, 0, started_at,
            ).unwrap();
            let worker_resources = missing_worker.world.resources;
            missing_worker.world.units.remove(&worker);
            assert!(matches!(
                missing_worker.claim_worker_production(worker, started_at + 300),
                Err(SessionError::Engine(EngineError::UnitMissing))
            ));
            assert_eq!(missing_worker.world.resources, worker_resources);
            assert!(missing_worker.world.worker_jobs.contains_key(&worker));
        }

        #[test]
        fn failed_simulation_tick_does_not_commit_partial_unit_movement() {
            let mut session = NativeSession::new(10, 10, rich_resources()).unwrap();
            let first = session.seed_unit(
                1007, GridPoint { x: 0, y: 0 }, crate::PLAYER_SELF,
            ).unwrap();
            let second = session.seed_unit(
                1007, GridPoint { x: 5, y: 5 }, crate::PLAYER_SELF,
            ).unwrap();

            // Enclose the second unit's destination. The first unit has a short,
            // valid path, but the later unit cannot reach its destination.
            let obstacles = [
                GridPoint { x: 7, y: 8 },
                GridPoint { x: 9, y: 8 },
                GridPoint { x: 8, y: 7 },
                GridPoint { x: 8, y: 9 },
            ];
            for (offset, position) in obstacles.into_iter().enumerate() {
                let instance_id = 3 + offset as u64;
                session.world.buildings.insert(instance_id, crate::BuildingInstance {
                    instance_id,
                    definition_id: 1,
                    position,
                    rotation_quadrants: 0,
                    footprint_width: 1,
                    footprint_height: 1,
                    health: 100,
                    level: 1,
                    owner: crate::PLAYER_NEUTRAL,
                    collections_used: 0,
                    last_collected_at: 0,
                    construction_started_at: 0,
                    construction_complete_at: 0,
                    construction_xp_pending: false,
                    attack_cooldown: 0,
                });
            }
            session.world.next_instance_id = 7;
            session.order_unit_move(first, GridPoint { x: 1, y: 0 }).unwrap();
            session.order_unit_move(second, GridPoint { x: 8, y: 8 }).unwrap();

            assert!(matches!(
                session.advance_tick(),
                Err(SessionError::Engine(EngineError::PathNotFound))
            ));
            assert_eq!(session.world.tick, 0);
            assert_eq!(session.world.units[&first].position, GridPoint { x: 0, y: 0 });
            assert_eq!(
                session.world.units[&second].movement_target,
                Some(GridPoint { x: 8, y: 8 })
            );
        }

        #[test]
        fn session_uses_preserved_catalogue_and_orders_real_units() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let building_id = session.seed_building(1, GridPoint { x: 2, y: 2 }, 0).unwrap();
            let unit_id = session.seed_unit(1002, GridPoint { x: 0, y: 0 }, 1).unwrap();
            session.order_unit_move(unit_id, GridPoint { x: 8, y: 8 }).unwrap();
            session.advance_tick().unwrap();
            assert_eq!(session.tick(), 1);

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["schema_version"], 12);
            assert_eq!(snapshot["tick"], 1);
            assert_eq!(snapshot["items"].as_array().unwrap().len(), 2);
            assert!(building_id > 0 && unit_id > 0);
        }

        #[test]
        fn player_building_waits_for_source_duration_and_persists_completion() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let now = current_unix_seconds() + 1_000;
            let factory = session.place_building_at(
                2, GridPoint { x: 2, y: 2 }, 0, now,
            ).unwrap();
            assert_eq!(session.world.experience, 0);

            assert!(matches!(
                session.collect_building(factory, now + 1),
                Err(SessionError::Engine(EngineError::BuildingUnderConstruction {
                    remaining_seconds: 4,
                }))
            ));

            let save = session.save_json().unwrap();
            let mut restored = NativeSession::from_save(&save).unwrap();
            let snapshot: serde_json::Value =
                serde_json::from_slice(&restored.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["constructing_buildings"].as_array().unwrap().len(), 1);

            let collected = restored.collect_building(factory, now + 5).unwrap();
            assert_eq!(collected.amount, 150);
            assert_eq!(collected.experience, 7);
            assert_eq!(restored.world.experience, 12); // 5 build XP + 7 collection XP.
            assert_eq!(
                restored.world.buildings[&factory].construction_xp_pending,
                false
            );

            let saved_again = restored.save_json().unwrap();
            let reloaded = NativeSession::from_save(&saved_again).unwrap();
            assert_eq!(reloaded.world.experience, 12);
            assert_eq!(reloaded.world.level, 1);
        }

        #[test]
        fn training_enforces_population_capacity_inside_native_session() {
            let mut session = NativeSession::new(40, 40, rich_resources()).unwrap();
            let facility = session.seed_building(
                30, GridPoint { x: 30, y: 30 }, 0,
            ).unwrap();
            assert!(facility > 0);

            // At level one the preserved base plus per-level allowance is 23.
            for index in 0..23 {
                session.seed_unit(
                    1001,
                    GridPoint { x: (index % 12) as i32, y: (index / 12) as i32 },
                    PLAYER_SELF,
                ).unwrap();
            }
            let before_units = session.world.units.len();
            let before_resources = session.world.resources;
            assert_eq!(
                calculate_population_snapshot(&session.world, &session.catalog).estimated_available,
                0
            );
            assert!(matches!(
                session.train_unit(
                    1007, GridPoint { x: 15, y: 15 }, PLAYER_SELF, 1_700_000_000,
                ),
                Err(SessionError::Engine(EngineError::PopulationLimitReached))
            ));
            assert_eq!(session.world.units.len(), before_units);
            assert_eq!(session.world.resources, before_resources);

            // A completed source house increases population allowance by its catalogue value.
            session.seed_building(1, GridPoint { x: 25, y: 25 }, 0).unwrap();
            let trained = session.train_unit(
                1007, GridPoint { x: 15, y: 15 }, PLAYER_SELF, 1_700_000_001,
            ).unwrap();
            assert!(trained > 0);
            let population = calculate_population_snapshot(&session.world, &session.catalog);
            assert_eq!(population.used, 24);
            assert_eq!(population.estimated_capacity, 26);
            assert_eq!(population.estimated_available, 2);
        }

        #[test]
        fn training_facility_cannot_train_until_its_construction_finishes() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let now = current_unix_seconds() + 1_000;
            session.place_building_at(
                30, GridPoint { x: 1, y: 1 }, 0, now,
            ).unwrap();

            assert!(matches!(
                session.train_unit(1007, GridPoint { x: 6, y: 6 }, 1, now + 1),
                Err(SessionError::TrainingFacilityMissing(1007))
            ));
            let trained = session.train_unit(
                1007, GridPoint { x: 6, y: 6 }, 1, now + 5,
            ).unwrap();
            assert!(trained > 0);
            assert_eq!(session.world.level, 1);
        }

        #[test]
        fn catalogue_buildings_collect_their_declared_resource_and_limits() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let base_time = 1_700_000_000_u64;
            let wood_factory = session.place_building_at(
                2, GridPoint { x: 2, y: 2 }, 0, base_time - 10,
            ).unwrap();
            let first = session.collect_building(wood_factory, base_time).unwrap();
            assert_eq!(first.amount, 150);
            assert_eq!(first.resource, crate::ResourceKind::Wood);
            assert_eq!(first.experience, 7);
            assert_eq!(first.remaining, None);
            assert_eq!(session.world.lifetime_collected_resources.wood, 150);
            assert_eq!(session.world.lifetime_collection_events.wood, 1);
            assert!(matches!(
                session.collect_building(wood_factory, base_time),
                Err(SessionError::Engine(EngineError::CollectionCoolingDown {
                    remaining_seconds: 1,
                }))
            ));
            let second = session.collect_building(wood_factory, base_time + 1).unwrap();
            assert_eq!(second.amount, 150);
            assert_eq!(session.world.lifetime_collected_resources.wood, 300);
            assert_eq!(session.world.lifetime_collection_events.wood, 2);
            assert_eq!(session.world.experience, 19);

            let stoneage_placed_at = base_time + 2;
            let stoneage = session.place_building_at(
                66, GridPoint { x: 5, y: 2 }, 0, stoneage_placed_at,
            ).unwrap();
            for index in 1..=25_u64 {
                let result = session.collect_building(
                    stoneage, stoneage_placed_at + index * 21_600
                ).unwrap();
                assert_eq!(result.resource, crate::ResourceKind::Steel);
                assert_eq!(result.experience, 20);
            }
            assert!(matches!(
                session.collect_building(stoneage, stoneage_placed_at + 26 * 21_600),
                Err(SessionError::Engine(EngineError::CollectionLimitReached))
            ));

            let house = session.seed_building(1, GridPoint { x: 8, y: 2 }, 0).unwrap();
            assert!(matches!(
                session.collect_building(house, stoneage_placed_at + 26 * 21_600),
                Err(SessionError::Engine(EngineError::NothingToCollect))
            ));

            let save = session.save_json().unwrap();
            let mut restored = NativeSession::from_save(&save).unwrap();
            assert_eq!(restored.world.lifetime_collected_resources, session.world.lifetime_collected_resources);
            assert_eq!(restored.world.lifetime_collection_events, session.world.lifetime_collection_events);
            assert_eq!(restored.world.lifetime_trees_harvested, session.world.lifetime_trees_harvested);
            assert_eq!(restored.world.experience, session.world.experience);
            assert!(matches!(
                restored.collect_building(stoneage, stoneage_placed_at + 26 * 21_600),
                Err(SessionError::Engine(EngineError::CollectionLimitReached))
            ));
        }

        #[test]
        fn collection_cooldown_and_experience_survive_save_restore() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let now = 1_700_000_000_u64;
            let factory = session.place_building_at(
                2, GridPoint { x: 2, y: 2 }, 0, now - 10,
            ).unwrap();
            let first = session.collect_building(factory, now).unwrap();
            assert_eq!(first.experience, 7);

            let save = session.save_json().unwrap();
            let mut restored = NativeSession::from_save(&save).unwrap();
            assert_eq!(restored.world.experience, 12);
            assert!(matches!(
                restored.collect_building(factory, now),
                Err(SessionError::Engine(EngineError::CollectionCoolingDown {
                    remaining_seconds: 1,
                }))
            ));
            let second = restored.collect_building(factory, now + 1).unwrap();
            assert_eq!(second.amount, 150);
            assert_eq!(restored.world.experience, 19);
        }

        #[test]
        fn snapshot_exposes_original_storage_globals_and_placed_silo_metadata() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.seed_building(932, GridPoint { x: 1, y: 1 }, 0).unwrap();
            session.seed_building(941, GridPoint { x: 6, y: 1 }, 0).unwrap();

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            let storage = &snapshot["storage"];
            assert_eq!(storage["base_resource_limits"]["gold"], 20_000);
            assert_eq!(storage["base_resource_limits"]["wood"], 20_000);
            assert_eq!(storage["base_resource_limits"]["oil"], 20_000);
            assert_eq!(storage["base_resource_limits"]["steel"], 20_000);
            assert_eq!(storage["limit_per_level_silo"], 0.2);
            assert_eq!(storage["depot_limits"]["g"][0], 1);
            assert_eq!(storage["depot_limits"]["w"][3], 25);

            let silos = storage["placed_silos"].as_array().unwrap();
            assert_eq!(silos.len(), 2);
            assert!(silos.iter().any(|silo| silo["population_value"] == 20_000));
            assert!(silos.iter().any(|silo| silo["population_value"] == 25_000));
        }

        #[test]
        fn snapshot_exposes_source_upgrade_targets_and_inventory_requirements() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.seed_building(2, GridPoint { x: 1, y: 1 }, 0).unwrap();
            session.seed_building(4, GridPoint { x: 4, y: 1 }, 0).unwrap();
            session.seed_building(18, GridPoint { x: 8, y: 1 }, 0).unwrap();

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            let options = snapshot["upgrade_options"].as_array().unwrap();
            assert_eq!(options.len(), 3);
            let wood = options.iter().find(|item| item["source_definition_id"] == 2).unwrap();
            assert_eq!(wood["target_definition_id"], 6);
            assert_eq!(wood["target_name"], "Wood Factory II");
            assert_eq!(wood["target_min_level"], 11);
            assert_eq!(wood["required_inventory_items"]["2"], 1);
            assert_eq!(wood["required_inventory_items"]["17"], 2);
            assert_eq!(wood["unlocked"], false);

            let steel = options.iter().find(|item| item["source_definition_id"] == 4).unwrap();
            assert_eq!(steel["target_definition_id"], 8);
            assert_eq!(steel["required_inventory_items"]["14"], 2);
            assert_eq!(steel["required_inventory_items"]["21"], 1);
            assert_eq!(steel["required_inventory_items"]["37"], 1);

            let market = options.iter().find(|item| item["source_definition_id"] == 18).unwrap();
            assert_eq!(market["target_definition_id"], 90);
            assert_eq!(market["required_inventory_items"]["1"], 2);
            assert_eq!(market["required_inventory_items"]["16"], 1);
            assert_eq!(market["required_inventory_items"]["38"], 1);
        }

        #[test]
        fn snapshot_exposes_only_units_supported_by_placed_training_buildings() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.seed_building(26, GridPoint { x: 1, y: 1 }, 0).unwrap();
            session.seed_building(30, GridPoint { x: 6, y: 1 }, 0).unwrap();
            // This facility is present in the village but remains locked until level 18.
            session.seed_building(54, GridPoint { x: 1, y: 6 }, 0).unwrap();

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            let available = snapshot["available_training_units"].as_array().unwrap();
            let ids: Vec<i64> = available.iter().map(|value| value.as_i64().unwrap()).collect();
            assert_eq!(ids, vec![1001, 1007]);
            let unlocked = snapshot["unlocked_buildings"].as_array().unwrap();
            let unlocked_ids: Vec<i64> =
                unlocked.iter().map(|value| value.as_i64().unwrap()).collect();
            assert!(unlocked_ids.contains(&26));
            assert!(unlocked_ids.contains(&30));
            assert!(!unlocked_ids.contains(&40)); // Jeep Garage I requires level 5.
            assert!(!unlocked_ids.contains(&54)); // Helicopter Hangar I requires level 18.
            assert!(!ids.contains(&1027)); // A placed but level-locked hangar cannot train helicopters.
        }

        #[test]
        fn starter_seeding_does_not_grant_player_construction_or_training_xp() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.seed_building(1, GridPoint { x: 1, y: 1 }, 0).unwrap();
            session.seed_unit(1007, GridPoint { x: 5, y: 5 }, 1).unwrap();
            assert_eq!(session.world.experience, 0);
            assert_eq!(session.world.level, 1);
            let seeded = session.world.buildings.values().next().unwrap();
            assert_eq!(seeded.construction_complete_at, 0);
            assert!(!seeded.construction_xp_pending);
        }

        #[test]
        fn placement_and_training_award_the_original_catalogue_experience() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let now = current_unix_seconds() + 1_000;
            let house = session.place_building_at(
                1, GridPoint { x: 4, y: 4 }, 0, now,
            ).unwrap();
            assert!(house > 0);
            assert_eq!(session.world.experience, 0);
            assert!(matches!(
                session.collect_building(house, now + 1),
                Err(SessionError::Engine(EngineError::BuildingUnderConstruction {
                    remaining_seconds: 4,
                }))
            ));
            // Completion awards the building XP once, even when the building
            // itself has no collectable resource.
            assert!(matches!(
                session.collect_building(house, now + 5),
                Err(SessionError::Engine(EngineError::NothingToCollect))
            ));
            assert_eq!(session.world.experience, 3);

            // Seed only the pre-existing training facility; training itself is
            // player-facing and must use the guarded API.
            session.seed_building(30, GridPoint { x: 1, y: 1 }, 0).unwrap();
            let soldier = session.train_unit(
                1007, GridPoint { x: 4, y: 4 }, 1, now + 6,
            ).unwrap();
            assert!(soldier > 0);
            assert_eq!(session.world.experience, 6);

            // XP is committed together with the action: failed placement or
            // training must not grant experience.
            let before_failure = session.world.experience;
            assert!(matches!(
                session.place_building_at(1, GridPoint { x: 4, y: 4 }, 0, now + 7),
                Err(SessionError::Engine(EngineError::Occupied))
            ));
            assert!(matches!(
                session.train_unit(1007, GridPoint { x: 4, y: 4 }, 1, now + 7),
                Err(SessionError::Engine(EngineError::Occupied))
            ));
            assert_eq!(session.world.experience, before_failure);
        }

        #[test]
        fn player_training_requires_a_valid_placed_facility_and_level() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            assert!(matches!(
                session.train_unit(1007, GridPoint { x: 2, y: 2 }, 1, 1_700_000_000),
                Err(SessionError::TrainingFacilityMissing(1007))
            ));

            session.seed_building(30, GridPoint { x: 1, y: 1 }, 0).unwrap();
            let soldier = session.train_unit(
                1007, GridPoint { x: 6, y: 6 }, 1, 1_700_000_001,
            ).unwrap();
            assert!(soldier > 0);
            assert_eq!(session.world.lifetime_units_trained.get(&1007), Some(&1));

            assert!(matches!(
                session.train_unit(1027, GridPoint { x: 7, y: 6 }, 1, 1_700_000_002),
                Err(SessionError::UnitLevelLocked { required: 4, current: 1 })
                    | Err(SessionError::TrainingFacilityMissing(1027))
            ));
        }

        #[test]
        fn player_placement_rejects_buildings_above_the_current_level() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            assert!(matches!(
                session.place_building_at(
                    40, GridPoint { x: 2, y: 2 }, 0, 1_700_000_000,
                ),
                Err(SessionError::BuildingLevelLocked { required: 5, current: 1 })
            ));
        }

        #[test]
        fn collection_crossing_a_level_threshold_grants_the_original_reward_once() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let before_wood = session.world.resources.wood;
            let now = 1_700_000_000_u64;
            session.world.experience = 33;
            let factory = session.place_building_at(
                2, GridPoint { x: 2, y: 2 }, 0, now - 10,
            ).unwrap();

            let first = session.collect_building(factory, now).unwrap();
            assert_eq!(first.experience, 7);
            assert_eq!(session.world.level, 2);
            // 150 from the factory plus the level-2 catalogue reward of 250 wood.
            assert_eq!(session.world.resources.wood, before_wood - 50 + 400);

            let save = session.save_json().unwrap();
            let mut restored = NativeSession::from_save(&save).unwrap();
            assert_eq!(restored.world.level, 2);
            let wood_before_second_collection = restored.world.resources.wood;
            restored.collect_building(factory, now + 1).unwrap();
            assert_eq!(restored.world.level, 2);
            // The second collection adds only its factory output; the level-2
            // reward is not repeated after restoring the save.
            assert_eq!(
                restored.world.resources.wood,
                wood_before_second_collection + 150
            );
        }

        #[test]
        fn legacy_save_derives_level_without_replaying_old_rewards() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.world.experience = 60;
            let before_wood = session.world.resources.wood;
            let mut save: serde_json::Value =
                serde_json::from_str(&session.save_json().unwrap()).unwrap();
            save["world"].as_object_mut().unwrap().remove("level");
            let restored = NativeSession::from_save(&save.to_string()).unwrap();
            assert_eq!(restored.world.level, 3);
            assert_eq!(restored.world.resources.wood, before_wood);
        }

        #[test]
        fn session_save_restores_catalogue_and_live_world() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.seed_building(1, GridPoint { x: 3, y: 3 }, 0).unwrap();
            session.seed_unit(1002, GridPoint { x: 0, y: 0 }, 1).unwrap();
            let save = session.save_json().unwrap();

            let mut restored = NativeSession::from_save(&save).unwrap();
            assert_eq!(restored.tick(), session.tick());
            let snapshot: serde_json::Value =
                serde_json::from_slice(&restored.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["items"].as_array().unwrap().len(), 2);
        }

        #[test]
        fn storage_caps_clamp_collections_and_expand_with_completed_silos() {
            let mut session = NativeSession::new(
                20, 20, ResourceBundle { gold: 10_000, cash: 500, wood: 19_900, oil: 5_000, steel: 5_000 },
            ).unwrap();
            assert!(session.world.storage_caps_active);
            let now = 1_700_000_000_u64;
            let factory = session.place_building_at(2, GridPoint { x: 2, y: 2 }, 0, now - 10).unwrap();
            // Wood started at 19_900 - 50 cost = 19_850; cap is 20_000.
            let first = session.collect_building(factory, now).unwrap();
            assert_eq!(first.amount, 150);
            assert_eq!(session.world.resources.wood, 20_000);
            // Further collection is rejected once the storage cap is reached.
            assert!(matches!(
                session.collect_building(factory, now + 5),
                Err(SessionError::Engine(EngineError::StorageLimitReached { resource: ResourceKind::Wood, limit: 20_000 }))
            ));
            // Adding a silo raises storage cap by 20_000 -> 40_000.
            session.seed_building(932, GridPoint { x: 8, y: 2 }, 0).unwrap();
            let second = session.collect_building(factory, now + 6).unwrap();
            assert_eq!(second.amount, 150);
            assert_eq!(session.world.resources.wood, 20_150);
        }

        #[test]
        fn research_lab_applies_unit_stat_bonuses_and_training_queue_completes() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.seed_building(26, GridPoint { x: 2, y: 2 }, 0).unwrap();
            session.seed_building(30, GridPoint { x: 8, y: 2 }, 0).unwrap();
            let now = 1_700_000_000_u64;

            session.start_research("armor_1", now).unwrap();
            assert!(matches!(
                session.start_research("weapons_1", now + 1),
                Err(SessionError::ResearchActive)
            ));
            let queue_id = session.enqueue_unit_training(1007, GridPoint { x: 6, y: 6 }, PLAYER_SELF, now + 5).unwrap();
            assert!(queue_id > 0);

            // Settle both research (+15% unit HP) and training queue completion via snapshot/save.
            session.complete_due_timers(now + 40).unwrap();
            assert!(session.world.completed_research.contains("armor_1"));
            assert!(session.world.training_queue.is_empty());
            assert_eq!(session.world.units.len(), 1);
            assert_eq!(session.world.lifetime_units_trained.get(&1007), Some(&1));
            let soldier_def = &session.catalog.units[&1007];
            let spawned = session.world.units.values().next().unwrap();
            let expected_hp = research::compute_research_bonuses(&session.world.completed_research)
                .scale_unit_hp(soldier_def.max_health);
            assert_eq!(spawned.health, expected_hp);
        }

        #[test]
        fn campaign_battle_grants_first_clear_reward_once_and_restores_home() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let home_house = session.seed_building(1, GridPoint { x: 2, y: 2 }, 0).unwrap();
            let soldier = session.seed_unit(1007, GridPoint { x: 6, y: 6 }, PLAYER_SELF).unwrap();
            let now = 1_700_000_000_u64;

            session.start_campaign(1, now).unwrap();
            assert!(session.world.active_campaign.is_some());
            assert!(!session.world.buildings.contains_key(&home_house));
            assert!(soldier > 0);

            // Eliminate enemies to win stage 1.
            session.world.buildings.retain(|_, b| b.owner != PLAYER_ENEMY);
            session.world.units.retain(|_, u| u.owner != PLAYER_ENEMY);
            session.advance_tick().unwrap();
            assert_eq!(
                session.world.active_campaign.as_ref().unwrap().outcome,
                CampaignBattleOutcome::Victory
            );

            let gold_before = session.world.resources.gold;
            assert!(session.finish_campaign(now + 10).unwrap());
            assert!(session.world.buildings.contains_key(&home_house));
            assert_eq!(session.world.resources.gold, gold_before + 1_200);

            // Replaying stage 1 will not grant the first-clear reward twice.
            session.start_campaign(1, now + 20).unwrap();
            session.world.buildings.retain(|_, b| b.owner != PLAYER_ENEMY);
            session.world.units.retain(|_, u| u.owner != PLAYER_ENEMY);
            session.advance_tick().unwrap();
            assert!(!session.finish_campaign(now + 30).unwrap());
            assert_eq!(session.world.resources.gold, gold_before + 1_200);
        }

        #[test]
        fn lifetime_quest_statistics_survive_saves_and_old_save_defaults() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let before_checksum = session.world_checksum();
            session.world.record_resource_collection(ResourceKind::Gold, 100);
            session.world.record_resource_collection(ResourceKind::Gold, 150);
            session.world.record_resource_collection(ResourceKind::Gold, 200);
            session.world.record_resource_collection(ResourceKind::Wood, 50);
            session.world.record_unit_trained(1007);
            session.world.lifetime_expansions_bought = 2;
            session.world.lifetime_trees_harvested = 7;
            assert_ne!(session.world_checksum(), before_checksum);
            assert_eq!(session.goal_progress(12), Some((3, 3, true)));
            assert_eq!(session.goal_progress(5), Some((7, 7, true)));
            assert_eq!(session.goal_progress(43), Some((2, 2, true)));
            assert_eq!(session.goal_progress(53), Some((2, 3, false)));

            let encoded = session.save_json().unwrap();
            let restored = NativeSession::from_save(&encoded).unwrap();
            assert_eq!(restored.world.lifetime_collected_resources.gold, 450);
            assert_eq!(restored.world.lifetime_collection_events.gold, 3);
            assert_eq!(restored.world.lifetime_units_trained.get(&1007), Some(&1));
            assert_eq!(restored.world.lifetime_expansions_bought, 2);
            assert_eq!(restored.world.lifetime_trees_harvested, 7);
            assert_eq!(restored.goal_progress(12), Some((3, 3, true)));
            assert_eq!(restored.goal_progress(5), Some((7, 7, true)));
            assert_eq!(restored.goal_progress(43), Some((2, 2, true)));

            let mut legacy_save: serde_json::Value = serde_json::from_str(&encoded).unwrap();
            for key in [
                "empire_name",
                "lifetime_collected_resources",
                "lifetime_collection_events",
                "lifetime_units_trained",
                "lifetime_expansions_bought",
                "lifetime_group_move_orders",
                "lifetime_trees_harvested",
                "enemy_buildings_destroyed",
                "enemy_units_defeated",
                "trolls_defeated",
            ] {
                legacy_save["world"].as_object_mut().unwrap().remove(key);
            }
            let migrated = NativeSession::from_save(&legacy_save.to_string()).unwrap();
            assert!(migrated.world.empire_name.is_empty());
            assert_eq!(migrated.world.lifetime_collected_resources, ResourceBundle::default());
            assert_eq!(migrated.world.lifetime_collection_events, ResourceBundle::default());
            assert!(migrated.world.lifetime_units_trained.is_empty());
            assert_eq!(migrated.world.lifetime_expansions_bought, 0);
            assert_eq!(migrated.world.lifetime_group_move_orders, 0);
            assert_eq!(migrated.world.lifetime_trees_harvested, 0);
        }

        #[test]
        fn group_move_assigns_distinct_cells_and_completes_goal_29() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let first = session.seed_unit(
                1007, GridPoint { x: 1, y: 1 }, PLAYER_SELF,
            ).unwrap();
            let second = session.seed_unit(
                1007, GridPoint { x: 2, y: 1 }, PLAYER_SELF,
            ).unwrap();
            assert_eq!(session.goal_progress(29), Some((0, 1, false)));

            let command = serde_json::json!({
                "seq": 1,
                "command": {
                    "type": "order_move_group",
                    "unit_ids": [first, second],
                    "x": 10,
                    "y": 10
                }
            }).to_string();
            session.apply_verified_command_json(&command).unwrap();

            let first_target = session.world.units[&first].movement_target.unwrap();
            let second_target = session.world.units[&second].movement_target.unwrap();
            assert_ne!(first_target, second_target);
            assert_eq!(session.world.lifetime_group_move_orders, 1);
            assert_eq!(session.goal_progress(29), Some((1, 1, true)));

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["quest_statistics"]["lifetime_group_move_orders"], 1);
            let restored = NativeSession::from_save(&session.save_json().unwrap()).unwrap();
            assert_eq!(restored.world.lifetime_group_move_orders, 1);
        }

        #[test]
        fn single_move_rejects_unreachable_destination_before_mutating_the_world() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let unit_id = session.seed_unit(
                1007, GridPoint { x: 1, y: 1 }, PLAYER_SELF,
            ).unwrap();
            for x in 0..20 {
                session.seed_building(92, GridPoint { x, y: 5 }, 0).unwrap();
            }
            let before = session.world_checksum();

            assert!(matches!(
                session.order_unit_move(unit_id, GridPoint { x: 10, y: 10 }),
                Err(SessionError::Engine(EngineError::PathNotFound))
            ));
            assert_eq!(session.world_checksum(), before);
            assert!(session.world.units[&unit_id].movement_target.is_none());
        }

        #[test]
        fn group_move_rejects_destinations_behind_a_complete_building_barrier() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let first = session.seed_unit(
                1007, GridPoint { x: 1, y: 1 }, PLAYER_SELF,
            ).unwrap();
            let second = session.seed_unit(
                1007, GridPoint { x: 2, y: 1 }, PLAYER_SELF,
            ).unwrap();
            for x in 0..20 {
                session.seed_building(92, GridPoint { x, y: 5 }, 0).unwrap();
            }
            let before = session.world_checksum();

            assert!(matches!(
                session.order_units_move(&[first, second], GridPoint { x: 10, y: 10 }),
                Err(SessionError::Engine(EngineError::PathNotFound))
            ));
            assert_eq!(session.world_checksum(), before);
            assert_eq!(session.world.lifetime_group_move_orders, 0);
            assert!(session.world.units[&first].movement_target.is_none());
            assert!(session.world.units[&second].movement_target.is_none());
        }

        #[test]
        fn group_move_rejects_invalid_members_without_partial_orders() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let player = session.seed_unit(
                1007, GridPoint { x: 1, y: 1 }, PLAYER_SELF,
            ).unwrap();
            let enemy = session.seed_unit(
                1007, GridPoint { x: 2, y: 1 }, PLAYER_ENEMY,
            ).unwrap();
            let before = session.world_checksum();

            assert!(matches!(
                session.order_units_move(&[player, enemy], GridPoint { x: 10, y: 10 }),
                Err(SessionError::Engine(EngineError::UnitNotOwned))
            ));
            assert_eq!(session.world_checksum(), before);
            assert_eq!(session.world.lifetime_group_move_orders, 0);
            assert!(session.world.units[&player].movement_target.is_none());
        }

        #[test]
        fn goal_claim_reports_the_gold_actually_granted_at_storage_cap() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.set_empire_name("Dawn").unwrap();
            session.set_storage_caps_active(true);
            let limit = session.effective_limit_for(Some(ResourceKind::Gold)).unwrap();
            session.world.resources.gold = limit - 1;

            let granted = session.claim_goal(31).unwrap();

            assert_eq!(granted, 1);
            assert_eq!(session.world.resources.gold, limit);
            assert!(session.world.claimed_goals.contains(&31));
        }

        #[test]
        fn empire_name_command_persists_and_completes_the_local_goal() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            assert_eq!(session.goal_progress(31), Some((0, 1, false)));

            let command = serde_json::json!({
                "seq": 1,
                "command": {
                    "type": "set_empire_name",
                    "name": "  Kingdom of Dawn  "
                }
            }).to_string();
            let receipt = session.apply_verified_command_json(&command).unwrap();
            assert_eq!(receipt.seq, 1);
            assert_eq!(session.world.empire_name, "Kingdom of Dawn");
            assert_eq!(session.goal_progress(31), Some((1, 1, true)));

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["empire_name"], "Kingdom of Dawn");
            assert_eq!(snapshot["command_seq"], 1);

            let saved = session.save_json().unwrap();
            let restored = NativeSession::from_save(&saved).unwrap();
            assert_eq!(restored.world.empire_name, "Kingdom of Dawn");
            assert_eq!(restored.goal_progress(31), Some((1, 1, true)));
        }

        #[test]
        fn empire_name_command_rejects_empty_long_and_controlled_values_atomically() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let too_long = "x".repeat(25);
            for name in ["", "   ", too_long.as_str(), "bad\nname"] {
                let command = serde_json::json!({
                    "seq": 1,
                    "command": { "type": "set_empire_name", "name": name }
                }).to_string();
                assert!(matches!(
                    session.apply_verified_command_json(&command),
                    Err(SessionError::Engine(EngineError::InvalidCommand))
                ));
                assert_eq!(session.world.command_seq, 0);
                assert!(session.world.empire_name.is_empty());
            }
        }

        #[test]
        fn training_goals_count_completed_training_not_seeded_units() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.seed_unit(1001, GridPoint { x: 0, y: 0 }, PLAYER_SELF).unwrap();
            assert_eq!(session.goal_progress(2), Some((0, 1, false)));

            session.seed_building(26, GridPoint { x: 2, y: 2 }, 0).unwrap();
            session.train_unit(1001, GridPoint { x: 1, y: 0 }, PLAYER_SELF, 1_700_000_000).unwrap();
            assert_eq!(session.goal_progress(2), Some((1, 1, true)));

            session.seed_building(30, GridPoint { x: 8, y: 2 }, 0).unwrap();
            assert_eq!(session.goal_progress(8), Some((1, 1, true)));
            assert_eq!(session.goal_progress(9), Some((0, 3, false)));
            session.world.lifetime_units_trained.insert(1187, 2);
            session.world.lifetime_units_trained.insert(1207, 4);
            assert_eq!(session.goal_progress(23), Some((2, 3, false)));
            session.world.lifetime_units_trained.insert(1260, 1);
            assert_eq!(session.goal_progress(23), Some((3, 3, true)));
            session.seed_building(241, GridPoint { x: 12, y: 2 }, 0).unwrap();
            assert_eq!(session.goal_progress(22), Some((1, 1, true)));
        }

        #[test]
        fn player_combat_destruction_advances_enemy_building_and_unit_goals() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let attacker = session.seed_unit(1007, GridPoint { x: 1, y: 1 }, PLAYER_SELF).unwrap();
            let enemy_unit = session.seed_unit(1007, GridPoint { x: 10, y: 10 }, PLAYER_ENEMY).unwrap();
            let enemy_building = session.seed_building_for_owner(
                1, GridPoint { x: 14, y: 14 }, 0, PLAYER_ENEMY,
            ).unwrap();
            let mut next_world = session.world.clone();
            let events = [
                CombatEvent {
                    tick: 1,
                    attacker_id: attacker,
                    target_id: enemy_unit,
                    target_x: 10,
                    target_y: 10,
                    target_width: 1,
                    target_height: 1,
                    damage: 100,
                    target_destroyed: true,
                    target_is_unit: true,
                    attacker_is_building: false,
                    attacker_x: 1,
                    attacker_y: 1,
                },
                CombatEvent {
                    tick: 1,
                    attacker_id: attacker,
                    target_id: enemy_building,
                    target_x: 14,
                    target_y: 14,
                    target_width: 2,
                    target_height: 2,
                    damage: 100,
                    target_destroyed: true,
                    target_is_unit: false,
                    attacker_is_building: false,
                    attacker_x: 1,
                    attacker_y: 1,
                },
            ];
            session.record_combat_statistics(&mut next_world, &events);
            assert_eq!(next_world.enemy_units_defeated, 1);
            assert_eq!(next_world.enemy_buildings_destroyed, 1);
            assert_eq!(next_world.trolls_defeated, 0);
            session.world = next_world;
            assert_eq!(session.goal_progress(26), Some((1, 1, true)));
            assert_eq!(session.goal_progress(40), Some((1, 5, false)));
        }

        #[test]
        fn bought_animal_inventory_items_do_not_fake_capture_objectives() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.buy_inventory_item(64, 1).unwrap();
            session.buy_inventory_item(63, 1).unwrap();

            assert_eq!(session.world.inventory.get(&64), Some(&1));
            assert_eq!(session.world.inventory.get(&63), Some(&1));
            assert_eq!(session.goal_progress(33), Some((0, 1, false)));
            assert_eq!(session.goal_progress(51), Some((0, 3, false)));
        }

        #[test]
        fn decoration_and_wonder_goals_use_source_properties() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.seed_building(92, GridPoint { x: 1, y: 1 }, 0).unwrap();
            assert_eq!(session.goal_progress(28), Some((1, 5, false)));

            session.seed_building(176, GridPoint { x: 10, y: 10 }, 0).unwrap();
            assert_eq!(session.goal_progress(54), Some((1, 1, true)));
            assert_eq!(session.goal_progress(66), Some((1, 2, false)));
        }

        #[test]
        fn villager_farm_assignment_goal_requires_a_real_farm_job() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let factory_worker = session.seed_unit(
                1001, GridPoint { x: 1, y: 1 }, PLAYER_SELF,
            ).unwrap();
            let farm_worker = session.seed_unit(
                1001, GridPoint { x: 2, y: 1 }, PLAYER_SELF,
            ).unwrap();
            let wood_factory = session.seed_building(
                2, GridPoint { x: 4, y: 2 }, 0,
            ).unwrap();
            let farm = session.seed_building(
                108, GridPoint { x: 8, y: 2 }, 0,
            ).unwrap();

            assert_eq!(session.goal_progress(3), Some((0, 1, false)));
            session.assign_worker(factory_worker, wood_factory, PLAYER_SELF, 1, 1_700_000_000).unwrap();
            assert_eq!(session.goal_progress(3), Some((0, 1, false)));
            session.assign_worker(farm_worker, farm, PLAYER_SELF, 1, 1_700_000_001).unwrap();
            assert_eq!(session.goal_progress(3), Some((1, 1, true)));
        }

        #[test]
        fn cow_ranch_goal_does_not_count_the_cow_farm_field() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.seed_building(110, GridPoint { x: 2, y: 2 }, 0).unwrap();
            assert_eq!(session.goal_progress(34), Some((0, 1, false)));
        }

        #[test]
        fn tree_harvest_goal_counts_tree_nodes_not_wood_factories() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            let now = 1_700_000_000_u64;
            let factory = session.seed_building(2, GridPoint { x: 2, y: 2 }, 0).unwrap();
            session.collect_building(factory, now).unwrap();
            assert_eq!(session.world.lifetime_trees_harvested, 0);
            assert_eq!(session.goal_progress(5), Some((0, 7, false)));

            let tree = session.seed_building(905, GridPoint { x: 6, y: 2 }, 0).unwrap();
            for count in 0..7_u64 {
                session.collect_building(tree, now + count * 6).unwrap();
            }
            assert_eq!(session.world.lifetime_trees_harvested, 7);
            assert_eq!(session.goal_progress(5), Some((7, 7, true)));
            assert_eq!(session.goal_progress(32), Some((7, 10, false)));
        }

        #[test]
        fn ordinary_gold_collections_do_not_complete_gold_vein_objectives() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.world.record_resource_collection(ResourceKind::Gold, 10_000);
            assert_eq!(session.goal_progress(12), Some((0, 3, false)));
            assert_eq!(session.goal_progress(38), Some((0, 10, false)));
        }

        #[test]
        fn farm_objectives_count_only_farm_buildings_and_their_collections() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            session.seed_building(2, GridPoint { x: 2, y: 2 }, 0).unwrap();
            assert_eq!(session.goal_progress(1), Some((0, 1, false)));
            let farm_id = session.seed_building(108, GridPoint { x: 6, y: 2 }, 0).unwrap();

            assert_eq!(session.goal_progress(1), Some((1, 1, true)));
            assert_eq!(session.goal_progress(18), Some((1, 5, false)));
            assert_eq!(session.goal_progress(4), Some((0, 1, false)));
            assert_eq!(session.goal_progress(17), Some((0, 1, false)));

            session.world.buildings.get_mut(&farm_id).unwrap().collections_used = 9;
            assert_eq!(session.goal_progress(4), Some((1, 1, true)));
            assert_eq!(session.goal_progress(36), Some((1, 5, false)));
            let second_farm = session.seed_building(109, GridPoint { x: 10, y: 2 }, 0).unwrap();
            session.world.buildings.get_mut(&second_farm).unwrap().collections_used = 1;
            assert_eq!(session.goal_progress(36), Some((2, 5, false)));
        }

        #[test]
        fn goals_store_import_and_verified_commands_prevent_duplicates() {
            let mut session = NativeSession::new(20, 20, rich_resources()).unwrap();
            // Unsupported social-era goals must never become claimable from generic buildings.
            assert_eq!(session.goal_progress(25), Some((0, 1, false)));
            assert_eq!(session.goal_progress(5), Some((0, 7, false)));
            assert!(matches!(session.claim_goal(25), Err(SessionError::GoalNotCompleted)));
            // Empty fresh world cannot claim unfulfilled goals.
            if let Some(unmet_id) = session.catalog.goals.iter()
                .find(|g| session.goal_progress(g.id).is_some_and(|(_, _, done)| !done))
                .map(|g| g.id)
            {
                assert!(matches!(session.claim_goal(unmet_id), Err(SessionError::GoalNotCompleted)));
            }

            // Populate a starter village so multiple goals become genuinely completed.
            session.seed_building(26, GridPoint { x: 2, y: 2 }, 0).unwrap();
            session.seed_building(1, GridPoint { x: 8, y: 2 }, 0).unwrap();
            session.seed_building(2, GridPoint { x: 12, y: 2 }, 0).unwrap();
            session.seed_unit(1001, GridPoint { x: 1, y: 8 }, PLAYER_SELF).unwrap();
            session.seed_unit(1007, GridPoint { x: 2, y: 8 }, PLAYER_SELF).unwrap();
            // A command center and wood factory are not farms; only the source farm
            // subcategory advances the farm objective.
            assert_eq!(session.goal_progress(1), Some((0, 1, false)));
            assert_eq!(session.goal_progress(18), Some((0, 5, false)));
            assert_eq!(session.goal_progress(7), Some((1, 1, true)));
            assert_eq!(session.goal_progress(2), Some((1, 1, true)));
            let completed_goal_id = session.catalog.goals.iter()
                .find(|g| session.goal_progress(g.id).is_some_and(|(_, _, done)| done))
                .expect("seeded village completes at least one goal")
                .id;
            let gold_before = session.world.resources.gold;
            let reward = session.claim_goal(completed_goal_id).unwrap();
            assert_eq!(session.world.resources.gold, gold_before + reward);
            assert!(matches!(session.claim_goal(completed_goal_id), Err(SessionError::GoalAlreadyClaimed)));

            session.buy_inventory_item(2, 3).unwrap();
            assert_eq!(session.world.inventory.get(&2), Some(&3));

            let envelope = serde_json::json!({
                "seq": 1,
                "command": { "type": "advance_tick" }
            }).to_string();
            let receipt = session.apply_verified_command_json(&envelope).unwrap();
            assert_eq!(receipt.seq, 1);
            assert_ne!(receipt.checksum_before, receipt.checksum_after);
            assert!(matches!(
                session.apply_verified_command_json(&envelope),
                Err(SessionError::Engine(EngineError::InvalidCommand))
            ));

            let legacy = r#"{
                "playerInfo": {
                    "default_map": 0,
                    "cash": 55,
                    "name": "Player Account",
                    "map_names": ["Legacy Empire"]
                },
                "privateState": {"inventoryItems": {"2": 4}},
                "maps": [{
                    "gold": 1200, "wood": 600, "oil": 300, "steel": 400, "xp": 50,
                    "expansions": [35, 36, 45, 46, 47, 37, 57, 47, 0, 100000],
                    "items": [[1, 2, 2, 0, 0, 0, {}, 1], [1007, 8, 8, 0, 0, 0, {}, 1]]
                }]
            }"#;
            let (imported, report) = NativeSession::import_legacy_save(legacy).unwrap();
            assert_eq!(report.imported_buildings, 1);
            assert_eq!(report.imported_units, 1);
            assert_eq!(imported.world.resources.cash, 55);
            assert_eq!(imported.world.inventory.get(&2), Some(&4));
            assert_eq!(imported.world.empire_name, "Legacy Empire");
            assert_eq!(imported.world.lifetime_expansions_bought, 3);
            assert_eq!(imported.goal_progress(43), Some((3, 2, true)));
            assert_eq!(imported.goal_progress(53), Some((3, 3, true)));
            assert_eq!(imported.goal_progress(65), Some((3, 4, false)));
        }
    }


#[derive(Debug)]
pub enum SessionError {
    Catalog(CatalogError),
    Engine(EngineError),
    Save(SaveError),
    SnapshotJson(serde_json::Error),
    BuildingDefinitionMissing,
    UnitDefinitionMissing,
    InvalidLevelState(u16),
    BuildingLevelLocked { required: u16, current: u16 },
    UnitLevelLocked { required: u16, current: u16 },
    TrainingFacilityMissing(i64),
    InvalidWorkerProductionState(u64),
    InvalidInventoryState(i64),
    ResearchUnavailable,
    ResearchActive,
    ResearchAlreadyCompleted,
    CampaignLocked,
    CampaignActive,
    CampaignNotActive,
    GoalMissing,
    GoalAlreadyClaimed,
    GoalNotCompleted,
    TrainingQueueFull,
    TrainingQueueItemMissing,
    LegacyImport(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SessionError {}
