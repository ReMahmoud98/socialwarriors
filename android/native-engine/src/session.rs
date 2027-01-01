//! High-level native gameplay session shared by the C ABI and Android host.

use crate::{
    advance_simulation_tick, build_render_scene, CatalogError, CombatEvent, EngineError,
    CollectionResult, GridPoint, NativeCatalog, ResourceBundle, RenderItem, SaveError, World, PLAYER_SELF,
    WorkerProductionJob, WorkerProductionResult,
};
use crate::catalog::LevelDefinition;
use serde::Serialize;

const MAX_PATH_EXPANSIONS_PER_TICK: usize = 4096;

pub struct NativeSession {
    world: World,
    catalog: NativeCatalog,
    last_combat_events: Vec<CombatEvent>,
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
        let world = World::new(width, height, resources).map_err(SessionError::Engine)?;
        Ok(Self { world, catalog, last_combat_events: Vec::new() })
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
        let mut session = Self { world, catalog, last_combat_events: Vec::new() };
        // Settle construction timers that elapsed while the game was closed.
        // Completion and XP are committed atomically by the shared settlement path.
        let now_unix_seconds = current_unix_seconds();
        if now_unix_seconds > 0 {
            session.complete_due_constructions(now_unix_seconds)?;
        }
        Ok(session)
    }

    /// Grant catalogue inventory from a validated quest, collection, or reward transaction.
    /// The native session does not infer rewards; callers must provide the exact source item ID.
    pub fn add_inventory_item(&mut self, item_id: i64, quantity: u32) -> Result<(), SessionError> {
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

    /// Consume an owned inventory item for a validated purchase, quest, or game transaction.
    pub fn remove_inventory_item(
        &mut self,
        item_id: i64,
        quantity: u32,
    ) -> Result<(), SessionError> {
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
        if self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?.owner != PLAYER_SELF
        {
            return Err(SessionError::Engine(EngineError::BuildingNotOwned));
        }
        self.complete_due_constructions(now_unix_seconds)?;
        let definition_id = self.world.buildings.get(&building_id)
            .ok_or(SessionError::Engine(EngineError::BuildingMissing))?
            .definition_id;
        let definition = self.catalog.buildings.get(&definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        // Apply collection, XP, level changes, and level-up rewards atomically.
        let mut next_world = self.world.clone();
        let result = next_world.collect_building(building_id, definition, now_unix_seconds)
            .map_err(SessionError::Engine)?;
        advance_level_progression(&mut next_world, &self.catalog.levels)?;
        self.world = next_world;
        Ok(result)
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
        let next_resources = self.world.resources
            .checked_add_collection(job.resource, job.amount)
            .ok_or(SessionError::Engine(EngineError::ResourceOverflow))?;
        self.world.resources = next_resources;
        self.world.worker_jobs.remove(&worker_id);
        Ok(WorkerProductionResult {
            amount: job.amount,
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
        let required_population = population.used.saturating_add(definition.population as u64);
        if required_population > population.estimated_capacity {
            return Err(SessionError::Engine(EngineError::PopulationLimitReached));
        }

        let mut next_world = self.world.clone();
        let instance_id = next_world.spawn_unit(definition, position, owner)
            .map_err(SessionError::Engine)?;
        grant_experience(
            &mut next_world, definition.experience_reward, &self.catalog.levels,
        )?;
        self.world = next_world;
        Ok(instance_id)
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
        self.world.order_unit_move(unit_id, target).map_err(SessionError::Engine)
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
        let target = self.world.buildings.get(&target_building_id)
            .ok_or(SessionError::Engine(EngineError::TargetMissing))?;
        if target.owner == unit.owner {
            return Err(SessionError::Engine(EngineError::FriendlyTarget));
        }
        self.world.order_unit_attack(unit_id, target_building_id).map_err(SessionError::Engine)
    }

    pub fn advance_tick(&mut self) -> Result<&[CombatEvent], SessionError> {
        // Resolve the entire simulation tick on a private copy. Pathfinding or combat
        // failures must not leave earlier unit movements, removals, or tick increments
        // committed while later units in the same tick failed to resolve.
        let mut next_world = self.world.clone();
        let combat_events = advance_simulation_tick(
            &mut next_world,
            &self.catalog.units,
            MAX_PATH_EXPANSIONS_PER_TICK,
        ).map_err(SessionError::Engine)?;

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

    pub fn save_json(&self) -> Result<String, SessionError> {
        crate::encode_save(&self.world).map_err(SessionError::Save)
    }

    pub fn snapshot_json(&mut self) -> Result<Vec<u8>, SessionError> {
        let now_unix_seconds = current_unix_seconds();
        self.complete_due_constructions(now_unix_seconds)?;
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
                Some(CollectionStatus {
                    instance_id: building.instance_id,
                    resource,
                    amount: definition.collect_amount,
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
        let items = build_render_scene(
            &self.world,
            &self.catalog.buildings,
            &self.catalog.units,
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

        let snapshot = SessionSnapshot {
            schema_version: 12,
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
            },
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
            assert!(matches!(
                session.collect_building(wood_factory, base_time),
                Err(SessionError::Engine(EngineError::CollectionCoolingDown {
                    remaining_seconds: 1,
                }))
            ));
            let second = session.collect_building(wood_factory, base_time + 1).unwrap();
            assert_eq!(second.amount, 150);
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
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SessionError {}
