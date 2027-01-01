//! Independent Social Wars simulation core.
//!
//! This crate deliberately does not embed Flash, Ruffle, Unity, Godot, or another game engine.
//! Platform rendering is supplied by a thin Android/OpenGL ES host in a later integration step.

use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

pub mod assets;
pub mod atlas;
pub mod catalog;
pub mod ffi;
pub mod render;
pub mod save;
pub mod session;
pub mod timeline;
pub use catalog::{CatalogError, NativeCatalog};
pub use save::{decode as decode_save, encode as encode_save, SaveError};

pub const ENGINE_PROTOCOL_VERSION: u32 = 1;

/// Player identifiers used by the preserved Social Wars map-item tuple.
pub const PLAYER_UNDECIDED: u8 = 0;
pub const PLAYER_SELF: u8 = 1;
pub const PLAYER_ENEMY: u8 = 2;
pub const PLAYER_NEUTRAL: u8 = 3;

fn default_building_owner() -> u8 { PLAYER_SELF }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GridPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBundle {
    pub gold: i64,
    pub cash: i64,
    pub wood: i64,
    pub oil: i64,
    pub steel: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceKind {
    Gold,
    Cash,
    Wood,
    Oil,
    Steel,
}

impl ResourceKind {
    pub fn from_catalog_code(value: &str) -> Option<Self> {
        match value {
            "g" => Some(Self::Gold),
            "c" => Some(Self::Cash),
            "w" => Some(Self::Wood),
            "o" => Some(Self::Oil),
            "s" => Some(Self::Steel),
            _ => None,
        }
    }

    pub fn ffi_code(self) -> u8 {
        match self {
            Self::Gold => 1,
            Self::Cash => 2,
            Self::Wood => 3,
            Self::Oil => 4,
            Self::Steel => 5,
        }
    }
}

impl ResourceBundle {
    pub fn can_afford(self, cost: Self) -> bool {
        self.gold >= cost.gold && self.cash >= cost.cash && self.wood >= cost.wood
            && self.oil >= cost.oil && self.steel >= cost.steel
    }

    pub fn checked_sub(self, cost: Self) -> Option<Self> {
        if !self.can_afford(cost) { return None; }
        Some(Self {
            gold: self.gold - cost.gold,
            cash: self.cash - cost.cash,
            wood: self.wood - cost.wood,
            oil: self.oil - cost.oil,
            steel: self.steel - cost.steel,
        })
    }

    pub fn checked_add_collection(self, resource: ResourceKind, amount: i64) -> Option<Self> {
        if amount <= 0 { return None; }
        let mut next = self;
        let balance = match resource {
            ResourceKind::Gold => &mut next.gold,
            ResourceKind::Cash => &mut next.cash,
            ResourceKind::Wood => &mut next.wood,
            ResourceKind::Oil => &mut next.oil,
            ResourceKind::Steel => &mut next.steel,
        };
        *balance = balance.checked_add(amount)?;
        Some(next)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildingDefinition {
    pub id: i64,
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub max_health: u32,
    /// Original catalogue level required to place this building.
    pub min_level: u16,
    /// Whether the original catalogue exposes this definition in the build store.
    pub in_store: bool,
    pub category_id: u16,
    pub subcategory_id: u16,
    pub display_order: i32,
    /// Original construction duration, expressed in seconds.
    pub build_time_seconds: u64,
    /// Experience granted when this building is successfully placed/completed.
    pub experience_reward: u64,
    /// Original catalogue unit IDs that this building is allowed to train.
    pub trains_unit_ids: Vec<i64>,
    /// Next source-catalogue building definition in this upgrade chain.
    pub upgrade_to: Option<i64>,
    /// Inventory item IDs and quantities required to upgrade into this definition.
    pub upgrade_inventory_requirements: BTreeMap<i64, u32>,
    /// Original source-catalogue population/storage value for this building.
    pub population: u64,
    /// Original source-catalogue worker/unit capacity.
    pub unit_capacity: u32,
    /// Source property: contributes population to the player's housing allowance.
    pub grants_population: bool,
    /// Source property: increases the player's population cap when completed.
    pub raises_population_cap: bool,
    /// Parsed source property flags used by storage and economy rules.
    pub is_silo: bool,
    pub is_depot: bool,
    pub cost: ResourceBundle,
    pub sprite_key: String,
    pub collect_amount: i64,
    pub collect_resource: Option<ResourceKind>,
    pub collect_experience: u64,
    pub activation_seconds: u64,
    /// Zero in the source catalogue is treated as unlimited collections.
    pub max_collects: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildingInstance {
    pub instance_id: u64,
    pub definition_id: i64,
    pub position: GridPoint,
    pub rotation_quadrants: u8,
    pub footprint_width: u16,
    pub footprint_height: u16,
    pub health: u32,
    pub level: u16,
    /// Original map-item owner; missing values in existing native saves default to the player.
    #[serde(default = "default_building_owner")]
    pub owner: u8,
    #[serde(default)]
    pub collections_used: u32,
    /// Unix timestamp of placement or latest successful collection; zero marks a legacy instance.
    #[serde(default)]
    pub last_collected_at: u64,
    /// Start and completion timestamps for a player-placed building under construction.
    #[serde(default)]
    pub construction_started_at: u64,
    #[serde(default)]
    pub construction_complete_at: u64,
    /// XP is awarded once when the construction timer completes.
    #[serde(default)]
    pub construction_xp_pending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionResult {
    pub amount: i64,
    pub resource: ResourceKind,
    pub experience: u64,
    /// None means the catalogue defines no per-building collection limit.
    pub remaining: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitDefinition {
    pub id: i64,
    pub name: String,
    pub max_health: u32,
    /// Population consumed while this unit is owned by the player.
    pub population: u32,
    pub damage: u32,
    pub attack_range: u16,
    pub move_per_tick: u16,
    /// Original catalogue level required to train this unit.
    pub min_level: u16,
    /// Experience granted when this unit is successfully trained.
    pub experience_reward: u64,
    pub cost: ResourceBundle,
    pub sprite_key: String,
    /// Source properties identifying workers and resource-harvesting units.
    pub is_worker: bool,
    pub is_harvester: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitInstance {
    pub instance_id: u64,
    pub definition_id: i64,
    pub position: GridPoint,
    pub health: u32,
    pub target_building: Option<u64>,
    #[serde(default)]
    pub movement_target: Option<GridPoint>,
    pub owner: u8,
}

/// Persistent worker assignment. A completed job remains assigned until claimed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerProductionJob {
    pub worker_instance_id: u64,
    pub building_instance_id: u64,
    pub owner: u8,
    pub resource: ResourceKind,
    pub amount: i64,
    pub multiplier_milli: u32,
    pub started_at: u64,
    pub completes_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerProductionResult {
    pub amount: i64,
    pub resource: ResourceKind,
    pub worker_instance_id: u64,
    pub building_instance_id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct World {
    pub width: u16,
    pub height: u16,
    pub resources: ResourceBundle,
    #[serde(default)]
    pub experience: u64,
    /// Current original Social Wars level. Zero is reserved for legacy saves
    /// that predate level persistence and is reconciled when a session loads.
    #[serde(default)]
    pub level: u16,
    pub buildings: BTreeMap<u64, BuildingInstance>,
    pub units: BTreeMap<u64, UnitInstance>,
    #[serde(default)]
    pub worker_jobs: BTreeMap<u64, WorkerProductionJob>,
    /// Player-owned catalogue inventory items and their quantities.
    #[serde(default)]
    pub inventory: BTreeMap<i64, u32>,
    pub next_instance_id: u64,
    pub tick: u64,
}

impl World {
    pub fn new(width: u16, height: u16, resources: ResourceBundle) -> Result<Self, EngineError> {
        if width == 0 || height == 0 { return Err(EngineError::InvalidWorldSize); }
        Ok(Self {
            width, height, resources, experience: 0, level: 1,
            buildings: BTreeMap::new(),
            units: BTreeMap::new(),
            worker_jobs: BTreeMap::new(),
            inventory: BTreeMap::new(),
            next_instance_id: 1,
            tick: 0,
        })
    }

    pub fn collect_building(
        &mut self,
        building_id: u64,
        definition: &BuildingDefinition,
        now_unix_seconds: u64,
    ) -> Result<CollectionResult, EngineError> {
        if now_unix_seconds == 0 {
            return Err(EngineError::InvalidTimestamp);
        }
        let building = self.buildings.get(&building_id).ok_or(EngineError::BuildingMissing)?;
        if building.construction_complete_at > now_unix_seconds {
            return Err(EngineError::BuildingUnderConstruction {
                remaining_seconds: building.construction_complete_at - now_unix_seconds,
            });
        }
        if building.definition_id != definition.id {
            return Err(EngineError::BuildingDefinitionMismatch);
        }
        let resource = definition.collect_resource.ok_or(EngineError::NothingToCollect)?;
        if definition.collect_amount <= 0 {
            return Err(EngineError::NothingToCollect);
        }
        if definition.max_collects > 0 && building.collections_used >= definition.max_collects {
            return Err(EngineError::CollectionLimitReached);
        }
        if definition.activation_seconds > 0 && building.last_collected_at > 0 {
            let ready_at = building.last_collected_at
                .checked_add(definition.activation_seconds)
                .unwrap_or(u64::MAX);
            if now_unix_seconds < ready_at {
                return Err(EngineError::CollectionCoolingDown {
                    remaining_seconds: ready_at - now_unix_seconds,
                });
            }
        }
        let next_resources = self.resources
            .checked_add_collection(resource, definition.collect_amount)
            .ok_or(EngineError::ResourceOverflow)?;
        let next_experience = self.experience
            .checked_add(definition.collect_experience)
            .ok_or(EngineError::ExperienceOverflow)?;
        let next_used = building.collections_used
            .checked_add(1)
            .ok_or(EngineError::CollectionCountOverflow)?;
        self.resources = next_resources;
        self.experience = next_experience;
        let updated = self.buildings.get_mut(&building_id)
            .ok_or(EngineError::BuildingMissing)?;
        updated.collections_used = next_used;
        updated.last_collected_at = now_unix_seconds;
        Ok(CollectionResult {
            amount: definition.collect_amount,
            resource,
            experience: definition.collect_experience,
            remaining: (definition.max_collects > 0)
                .then_some(definition.max_collects.saturating_sub(next_used)),
        })
    }

    pub fn place_building_at(
        &mut self,
        definition: &BuildingDefinition,
        position: GridPoint,
        rotation_quadrants: u8,
        placed_at_unix_seconds: u64,
    ) -> Result<u64, EngineError> {
        if placed_at_unix_seconds == 0 {
            return Err(EngineError::InvalidTimestamp);
        }
        // Validate the completion timestamp before charging resources or inserting
        // an instance, so an overflow cannot leave a half-placed building behind.
        let construction_complete_at = if definition.build_time_seconds > 0 {
            Some(placed_at_unix_seconds.checked_add(definition.build_time_seconds)
                .ok_or(EngineError::TimeOverflow)?)
        } else {
            None
        };
        let instance_id = self.place_building(definition, position, rotation_quadrants)?;
        let building = self.buildings.get_mut(&instance_id).ok_or(EngineError::BuildingMissing)?;
        building.last_collected_at = placed_at_unix_seconds;
        if let Some(complete_at) = construction_complete_at {
            building.construction_started_at = placed_at_unix_seconds;
            building.construction_complete_at = complete_at;
            building.construction_xp_pending = true;
        }
        Ok(instance_id)
    }

    pub fn place_building(
        &mut self,
        definition: &BuildingDefinition,
        position: GridPoint,
        rotation_quadrants: u8,
    ) -> Result<u64, EngineError> {
        self.place_building_for_owner(definition, position, rotation_quadrants, PLAYER_SELF)
    }

    pub fn place_building_for_owner(
        &mut self,
        definition: &BuildingDefinition,
        position: GridPoint,
        rotation_quadrants: u8,
        owner: u8,
    ) -> Result<u64, EngineError> {
        if owner > PLAYER_NEUTRAL {
            return Err(EngineError::InvalidOwner);
        }
        let rotation = rotation_quadrants % 2 == 1;
        let (w, h) = if rotation { (definition.height, definition.width) }
            else { (definition.width, definition.height) };
        if w == 0 || h == 0 || position.x < 0 || position.y < 0
            || position.x as u32 + w as u32 > self.width as u32
            || position.y as u32 + h as u32 > self.height as u32 {
            return Err(EngineError::OutOfBounds);
        }
        if self.buildings.values().any(|other| {
            rectangles_overlap(
                position, w, h, other.position,
                other.footprint_width, other.footprint_height,
            )
        }) || self.units.values().any(|unit| {
            let in_footprint = |point: GridPoint| {
                point.x >= position.x
                    && point.y >= position.y
                    && point.x < position.x + w as i32
                    && point.y < position.y + h as i32
            };
            in_footprint(unit.position)
                || unit.movement_target.is_some_and(in_footprint)
        }) {
            return Err(EngineError::Occupied);
        }
        let remaining = self.resources.checked_sub(definition.cost).ok_or(EngineError::InsufficientResources)?;
        let id = self.allocate_id()?;
        self.resources = remaining;
        self.buildings.insert(id, BuildingInstance {
            instance_id: id, definition_id: definition.id, position,
            rotation_quadrants: rotation_quadrants % 4,
            footprint_width: w,
            footprint_height: h,
            health: definition.max_health, level: 1, owner,
            collections_used: 0, last_collected_at: 0,
            construction_started_at: 0, construction_complete_at: 0,
            construction_xp_pending: false,
        });
        Ok(id)
    }

    /// Relocate a placed building while preserving its identity and all stored state.
    /// Mirrors the original map-item `move` command, which changes only x/y.
    pub fn move_building(&mut self, building_id: u64, position: GridPoint) -> Result<(), EngineError> {
        let building = self.buildings.get(&building_id).ok_or(EngineError::BuildingMissing)?;
        let width = building.footprint_width;
        let height = building.footprint_height;
        if position.x < 0 || position.y < 0
            || position.x as u32 + width as u32 > self.width as u32
            || position.y as u32 + height as u32 > self.height as u32
        {
            return Err(EngineError::OutOfBounds);
        }
        let overlaps_building = self.buildings.values().any(|other| {
            other.instance_id != building_id && rectangles_overlap(
                position, width, height, other.position,
                other.footprint_width, other.footprint_height,
            )
        });
        let inside_new_footprint = |point: GridPoint| {
            point.x >= position.x
                && point.y >= position.y
                && point.x < position.x + width as i32
                && point.y < position.y + height as i32
        };
        let overlaps_unit = self.units.values().any(|unit| {
            inside_new_footprint(unit.position)
                || unit.movement_target.is_some_and(inside_new_footprint)
        });
        if overlaps_building || overlaps_unit {
            return Err(EngineError::Occupied);
        }
        self.buildings.get_mut(&building_id)
            .ok_or(EngineError::BuildingMissing)?.position = position;
        Ok(())
    }

    pub fn spawn_unit(&mut self, definition: &UnitDefinition, position: GridPoint, owner: u8) -> Result<u64, EngineError> {
        if owner > PLAYER_NEUTRAL {
            return Err(EngineError::InvalidOwner);
        }
        if position.x < 0 || position.y < 0 || position.x >= self.width as i32 || position.y >= self.height as i32 {
            return Err(EngineError::OutOfBounds);
        }
        if self.buildings.values().any(|building| {
            position.x >= building.position.x
                && position.y >= building.position.y
                && position.x < building.position.x + building.footprint_width as i32
                && position.y < building.position.y + building.footprint_height as i32
        }) || self.units.values().any(|unit| {
            unit.position == position || unit.movement_target == Some(position)
        }) {
            return Err(EngineError::Occupied);
        }
        let remaining = self.resources.checked_sub(definition.cost)
            .ok_or(EngineError::InsufficientResources)?;
        let id = self.allocate_id()?;
        self.resources = remaining;
        self.units.insert(id, UnitInstance {
            instance_id: id, definition_id: definition.id, position,
            health: definition.max_health, target_building: None,
            movement_target: None, owner,
        });
        Ok(id)
    }

    pub fn order_unit_attack(&mut self, unit_id: u64, target_building: u64) -> Result<(), EngineError> {
        if !self.buildings.contains_key(&target_building) {
            return Err(EngineError::TargetMissing);
        }
        let unit = self.units.get_mut(&unit_id).ok_or(EngineError::UnitMissing)?;
        unit.target_building = Some(target_building);
        unit.movement_target = None;
        Ok(())
    }

    pub fn order_unit_move(&mut self, unit_id: u64, target: GridPoint) -> Result<(), EngineError> {
        if target.x < 0 || target.y < 0
            || target.x >= self.width as i32 || target.y >= self.height as i32
        {
            return Err(EngineError::OutOfBounds);
        }
        let moving_unit = self.units.get(&unit_id).ok_or(EngineError::UnitMissing)?;
        if self.buildings.values().any(|building| {
            target.x >= building.position.x
                && target.y >= building.position.y
                && target.x < building.position.x + building.footprint_width as i32
                && target.y < building.position.y + building.footprint_height as i32
        }) || self.units.values().any(|unit| {
            unit.instance_id != unit_id
                && (unit.position == target || unit.movement_target == Some(target))
        }) {
            return Err(EngineError::Occupied);
        }
        let already_there = moving_unit.position == target;
        let unit = self.units.get_mut(&unit_id).ok_or(EngineError::UnitMissing)?;
        unit.target_building = None;
        unit.movement_target = (!already_there).then_some(target);
        Ok(())
    }

    pub fn advance_tick(&mut self) -> Result<(), EngineError> {
        self.tick = self.tick.checked_add(1).ok_or(EngineError::IdExhausted)?;
        Ok(())
    }

    fn allocate_id(&mut self) -> Result<u64, EngineError> {
        let id = self.next_instance_id;
        self.next_instance_id = id.checked_add(1).ok_or(EngineError::IdExhausted)?;
        Ok(id)
    }
}

/// Immutable occupancy indexes reused by every A* candidate in one path request.
/// Building footprints are expanded once instead of scanning every object per neighbour.
struct PathBlockers {
    building_cells: BTreeSet<GridPoint>,
    unit_positions: BTreeSet<GridPoint>,
    unit_targets: BTreeSet<GridPoint>,
}

impl PathBlockers {
    fn from_world(world: &World) -> Self {
        let mut blockers = Self {
            building_cells: BTreeSet::new(),
            unit_positions: BTreeSet::new(),
            unit_targets: BTreeSet::new(),
        };
        let map_right = world.width as i32;
        let map_bottom = world.height as i32;
        for building in world.buildings.values() {
            let left = building.position.x.max(0);
            let top = building.position.y.max(0);
            let right = building.position.x
                .saturating_add(building.footprint_width as i32)
                .min(map_right);
            let bottom = building.position.y
                .saturating_add(building.footprint_height as i32)
                .min(map_bottom);
            for y in top..bottom {
                for x in left..right {
                    blockers.building_cells.insert(GridPoint { x, y });
                }
            }
        }
        for unit in world.units.values() {
            blockers.unit_positions.insert(unit.position);
            if let Some(target) = unit.movement_target {
                blockers.unit_targets.insert(target);
            }
        }
        blockers
    }

    #[inline]
    fn blocks(&self, point: GridPoint, start: GridPoint, goal: GridPoint) -> bool {
        self.building_cells.contains(&point)
            || (point != start && self.unit_positions.contains(&point))
            || (point != goal && self.unit_targets.contains(&point))
    }
}

/// Deterministic A* path search on the base grid. Building footprints are solid obstacles.
pub fn find_path(
    world: &World,
    start: GridPoint,
    goal: GridPoint,
    max_expansions: usize,
) -> Result<Vec<GridPoint>, EngineError> {
    let blockers = PathBlockers::from_world(world);
    find_path_with_blockers(world, start, goal, max_expansions, &blockers)
}

fn find_path_with_blockers(
    world: &World,
    start: GridPoint,
    goal: GridPoint,
    max_expansions: usize,
    blockers: &PathBlockers,
) -> Result<Vec<GridPoint>, EngineError> {
    let in_bounds = |p: GridPoint| {
        p.x >= 0 && p.y >= 0 && p.x < world.width as i32 && p.y < world.height as i32
    };
    if !in_bounds(start) || !in_bounds(goal) {
        return Err(EngineError::OutOfBounds);
    }
    if blockers.blocks(start, start, goal) || blockers.blocks(goal, start, goal) {
        return Err(EngineError::PathNotFound);
    }

    let heuristic = |p: GridPoint| (p.x - goal.x).abs() + (p.y - goal.y).abs();
    let mut frontier = BinaryHeap::new();
    let mut came_from = BTreeMap::<GridPoint, GridPoint>::new();
    let mut cost_so_far = BTreeMap::<GridPoint, i32>::new();
    cost_so_far.insert(start, 0);
    frontier.push(Reverse((heuristic(start), 0, start.x, start.y)));
    let mut expanded = 0usize;

    while let Some(Reverse((_priority, cost, x, y))) = frontier.pop() {
        let current = GridPoint { x, y };
        if cost_so_far.get(&current).copied() != Some(cost) {
            continue;
        }
        if current == goal {
            let mut path = vec![goal];
            let mut cursor = goal;
            while cursor != start {
                cursor = *came_from.get(&cursor).ok_or(EngineError::PathNotFound)?;
                path.push(cursor);
            }
            path.reverse();
            return Ok(path);
        }
        expanded += 1;
        if expanded > max_expansions {
            return Err(EngineError::PathSearchLimit);
        }

        // Fixed neighbour order makes equal-cost routes reproducible across devices.
        let neighbours = [
            GridPoint { x: x + 1, y },
            GridPoint { x, y: y + 1 },
            GridPoint { x: x - 1, y },
            GridPoint { x, y: y - 1 },
        ];
        for next in neighbours {
            if !in_bounds(next) || blockers.blocks(next, start, goal) {
                continue;
            }
            let next_cost = cost + 1;
            if cost_so_far.get(&next).is_some_and(|known| *known <= next_cost) {
                continue;
            }
            cost_so_far.insert(next, next_cost);
            came_from.insert(next, current);
            frontier.push(Reverse((
                next_cost + heuristic(next),
                next_cost,
                next.x,
                next.y,
            )));
        }
    }
    Err(EngineError::PathNotFound)
}

fn rectangles_overlap(a: GridPoint, aw: u16, ah: u16, b: GridPoint, bw: u16, bh: u16) -> bool {
    a.x < b.x + bw as i32 && a.x + aw as i32 > b.x
        && a.y < b.y + bh as i32 && a.y + ah as i32 > b.y
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatEvent {
    pub tick: u64,
    pub attacker_id: u64,
    pub target_id: u64,
    pub target_x: i32,
    pub target_y: i32,
    pub target_width: u16,
    pub target_height: u16,
    pub damage: u32,
    pub target_destroyed: bool,
}

/// Resolves one deterministic attack. Visual effects are emitted separately by the renderer.
pub fn resolve_attack(
    world: &mut World,
    attacker: &UnitInstance,
    definition: &UnitDefinition,
    target_id: u64,
) -> Result<CombatEvent, EngineError> {
    let current_attacker = world.units.get(&attacker.instance_id)
        .ok_or(EngineError::UnitMissing)?;
    if current_attacker != attacker {
        return Err(EngineError::InvalidAttacker);
    }
    if attacker.definition_id != definition.id {
        return Err(EngineError::UnitDefinitionMismatch);
    }
    let target = world.buildings.get_mut(&target_id).ok_or(EngineError::TargetMissing)?;
    let target_x = target.position.x;
    let target_y = target.position.y;
    let target_width = target.footprint_width;
    let target_height = target.footprint_height;
    let distance = distance_to_building(attacker.position, target);
    if distance > definition.attack_range as i32 { return Err(EngineError::OutOfRange); }
    target.health = target.health.saturating_sub(definition.damage);
    let destroyed = target.health == 0;
    if destroyed { world.buildings.remove(&target_id); }
    Ok(CombatEvent {
        tick: world.tick, attacker_id: attacker.instance_id, target_id,
        target_x, target_y, target_width, target_height,
        damage: definition.damage, target_destroyed: destroyed,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub instance_id: u64,
    pub owner: u8,
    pub sprite_key: String,
    pub world_x: f32,
    pub world_y: f32,
    pub footprint_width: u16,
    pub footprint_height: u16,
    pub layer: i16,
    pub animation: String,
}

fn distance_to_building(point: GridPoint, building: &BuildingInstance) -> i32 {
    let left = building.position.x;
    let top = building.position.y;
    let right = left + building.footprint_width as i32;
    let bottom = top + building.footprint_height as i32;
    let dx = if point.x < left { left - point.x }
        else if point.x >= right { point.x - right + 1 }
        else { 0 };
    let dy = if point.y < top { top - point.y }
        else if point.y >= bottom { point.y - bottom + 1 }
        else { 0 };
    dx + dy
}

fn nearest_attack_path(
    world: &World,
    start: GridPoint,
    target: &BuildingInstance,
    max_expansions: usize,
) -> Result<Vec<GridPoint>, EngineError> {
    let left = target.position.x;
    let top = target.position.y;
    let right = left + target.footprint_width as i32;
    let bottom = top + target.footprint_height as i32;
    let nearest_x = start.x.clamp(left, right - 1);
    let nearest_y = start.y.clamp(top, bottom - 1);
    let candidates = [
        GridPoint { x: left - 1, y: nearest_y },
        GridPoint { x: right, y: nearest_y },
        GridPoint { x: nearest_x, y: top - 1 },
        GridPoint { x: nearest_x, y: bottom },
    ];
    // All four candidate approaches share one world occupancy index.
    let blockers = PathBlockers::from_world(world);
    let mut best: Option<Vec<GridPoint>> = None;
    for goal in candidates {
        if goal.x < 0 || goal.y < 0 || goal.x >= world.width as i32 || goal.y >= world.height as i32 {
            continue;
        }
        let Ok(path) = find_path_with_blockers(
            world, start, goal, max_expansions, &blockers,
        ) else { continue };
        let replace = best.as_ref().is_none_or(|current| {
            (path.len(), path.last().map(|p| (p.x, p.y)))
                < (current.len(), current.last().map(|p| (p.x, p.y)))
        });
        if replace { best = Some(path); }
    }
    best.ok_or(EngineError::PathNotFound)
}

/// Advance one deterministic simulation tick. Ordered units path toward their target
/// footprint and attack as soon as their weapon range reaches it.
pub fn advance_simulation_tick(
    world: &mut World,
    unit_definitions: &BTreeMap<i64, UnitDefinition>,
    max_path_expansions: usize,
) -> Result<Vec<CombatEvent>, EngineError> {
    world.advance_tick()?;

    // Enemy units acquire player-owned buildings. Player, undecided and neutral units
    // remain command-driven. Clear any stale enemy target that is no longer player-owned.
    // BTreeMap iteration plus (distance, instance ID) ordering keeps target choice deterministic.
    let stale_enemy_targets: Vec<u64> = world.units.values()
        .filter(|unit| unit.owner == PLAYER_ENEMY)
        .filter(|unit| unit.target_building.is_some_and(|target_id| {
            world.buildings.get(&target_id)
                .is_none_or(|building| building.owner != PLAYER_SELF)
        }))
        .map(|unit| unit.instance_id)
        .collect();
    for unit_id in stale_enemy_targets {
        if let Some(unit) = world.units.get_mut(&unit_id) {
            unit.target_building = None;
        }
    }

    let autonomous_orders: Vec<(u64, u64)> = world.units.values()
        .filter(|unit| unit.owner == PLAYER_ENEMY
            && unit.target_building.is_none()
            && unit.movement_target.is_none())
        .filter_map(|unit| {
            world.buildings.values()
                .filter(|building| building.owner == PLAYER_SELF)
                .map(|building| (
                    distance_to_building(unit.position, building),
                    building.instance_id,
                ))
                .min()
                .map(|(_, target_id)| (unit.instance_id, target_id))
        })
        .collect();
    for (unit_id, target_id) in autonomous_orders {
        if let Some(unit) = world.units.get_mut(&unit_id) {
            unit.target_building = Some(target_id);
        }
    }

    let unit_ids: Vec<u64> = world.units.keys().copied().collect();
    let mut combat_events = Vec::new();

    for unit_id in unit_ids {
        let Some(unit) = world.units.get(&unit_id).cloned() else { continue };
        let Some(definition) = unit_definitions.get(&unit.definition_id)
            else { return Err(EngineError::UnitDefinitionMissing) };

        if let Some(target_id) = unit.target_building {
            let Some(target) = world.buildings.get(&target_id).cloned() else {
                if let Some(current) = world.units.get_mut(&unit_id) {
                    current.target_building = None;
                }
                continue;
            };

            if distance_to_building(unit.position, &target) <= definition.attack_range as i32 {
                combat_events.push(resolve_attack(world, &unit, definition, target_id)?);
                continue;
            }

            let path = nearest_attack_path(world, unit.position, &target, max_path_expansions)?;
            let travel = (definition.move_per_tick as usize).min(path.len().saturating_sub(1));
            if travel > 0 {
                if let Some(current) = world.units.get_mut(&unit_id) {
                    current.position = path[travel];
                }
            }
            continue;
        }

        let Some(goal) = unit.movement_target else { continue };
        if unit.position == goal {
            if let Some(current) = world.units.get_mut(&unit_id) {
                current.movement_target = None;
            }
            continue;
        }
        let path = find_path(world, unit.position, goal, max_path_expansions)?;
        let travel = (definition.move_per_tick as usize).min(path.len().saturating_sub(1));
        if travel > 0 {
            if let Some(current) = world.units.get_mut(&unit_id) {
                current.position = path[travel];
                if current.position == goal {
                    current.movement_target = None;
                }
            }
        }
    }
    Ok(combat_events)
}

/// A renderer-neutral scene packet. Android's native host can draw this with OpenGL ES.
pub fn build_render_scene(
    world: &World,
    building_definitions: &BTreeMap<i64, BuildingDefinition>,
    unit_definitions: &BTreeMap<i64, UnitDefinition>,
) -> Vec<RenderItem> {
    let mut scene = Vec::with_capacity(world.buildings.len() + world.units.len());
    for building in world.buildings.values() {
        if let Some(def) = building_definitions.get(&building.definition_id) {
            scene.push(RenderItem {
                instance_id: building.instance_id, owner: building.owner,
                sprite_key: def.sprite_key.clone(),
                world_x: building.position.x as f32, world_y: building.position.y as f32,
                footprint_width: building.footprint_width,
                footprint_height: building.footprint_height,
                layer: 0, animation: "idle".to_owned(),
            });
        }
    }
    for unit in world.units.values() {
        if let Some(def) = unit_definitions.get(&unit.definition_id) {
            let animation = if let Some(target_id) = unit.target_building {
                world.buildings.get(&target_id).map_or("idle", |target| {
                    if distance_to_building(unit.position, target) <= def.attack_range as i32 {
                        "attack"
                    } else {
                        "move"
                    }
                })
            } else if unit.movement_target.is_some() {
                "move"
            } else {
                "idle"
            };
            scene.push(RenderItem {
                instance_id: unit.instance_id, owner: unit.owner,
                sprite_key: def.sprite_key.clone(),
                world_x: unit.position.x as f32, world_y: unit.position.y as f32,
                footprint_width: 1, footprint_height: 1,
                layer: 1, animation: animation.to_owned(),
            });
        }
    }
    scene.sort_by(|a, b| a.world_y.total_cmp(&b.world_y).then(a.layer.cmp(&b.layer)).then(a.instance_id.cmp(&b.instance_id)));
    scene
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    InvalidWorldSize,
    OutOfBounds,
    Occupied,
    InsufficientResources,
    IdExhausted,
    BuildingMissing,
    BuildingDefinitionMismatch,
    NothingToCollect,
    CollectionLimitReached,
    CollectionCoolingDown { remaining_seconds: u64 },
    InvalidTimestamp,
    ResourceOverflow,
    ExperienceOverflow,
    TimeOverflow,
    BuildingUnderConstruction { remaining_seconds: u64 },
    CollectionCountOverflow,
    WorkerNotEligible,
    WorkerAlreadyAssigned,
    ProductionBuildingIneligible,
    ProductionCapacityReached,
    ProductionOptionMissing,
    ProductionTimeOverflow,
    ProductionYieldInvalid,
    ProductionNotReady { remaining_seconds: u64 },
    InvalidInventoryItem,
    InventoryAmountOverflow,
    InventoryItemMissing,
    InsufficientInventoryItems,
    UpgradeUnavailable,
    UpgradeCollision,
    BuildingNotPurchasable,
    BuildingNotOwned,
    InvalidOwner,
    UnitNotOwned,
    FriendlyTarget,
    PopulationLimitReached,
    TargetMissing,
    UnitMissing,
    UnitDefinitionMissing,
    UnitDefinitionMismatch,
    InvalidAttacker,
    OutOfRange,
    PathNotFound,
    PathSearchLimit,
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}
impl std::error::Error for EngineError {}


#[cfg(test)]
mod tests {
    use super::*;

    fn building(id: i64, width: u16, height: u16, cost: ResourceBundle) -> BuildingDefinition {
        BuildingDefinition {
            id, name: format!("building-{id}"), width, height, max_health: 100,
            min_level: 1, in_store: false, category_id: 0, subcategory_id: 0,
            display_order: 0, build_time_seconds: 0, experience_reward: 0,
            trains_unit_ids: Vec::new(), upgrade_to: None,
            upgrade_inventory_requirements: BTreeMap::new(), population: 0,
            unit_capacity: 0, grants_population: false, raises_population_cap: false,
            is_silo: false, is_depot: false, cost,
            sprite_key: format!("building/{id}"), collect_amount: 0,
            collect_resource: None, collect_experience: 0, activation_seconds: 0,
            max_collects: 0,
        }
    }

    fn unit(id: i64, damage: u32, range: u16) -> UnitDefinition {
        UnitDefinition {
            id, name: format!("unit-{id}"), max_health: 50, population: 1, damage,
            attack_range: range, move_per_tick: 1, min_level: 1, experience_reward: 0,
            cost: ResourceBundle::default(), sprite_key: format!("unit/{id}"),
            is_worker: false, is_harvester: false,
        }
    }

    #[test]
    fn placement_checks_bounds_overlap_and_costs() {
        let mut world = World::new(10, 10, ResourceBundle { gold: 100, wood: 50, ..Default::default() }).unwrap();
        let house = building(1, 2, 3, ResourceBundle { gold: 20, wood: 10, ..Default::default() });
        let id = world.place_building(&house, GridPoint { x: 1, y: 1 }, 0).unwrap();
        assert_eq!(id, 1);
        assert_eq!(world.resources.gold, 80);
        assert_eq!(world.place_building(&house, GridPoint { x: 2, y: 2 }, 0), Err(EngineError::Occupied));
        assert_eq!(world.place_building(&house, GridPoint { x: 9, y: 9 }, 0), Err(EngineError::OutOfBounds));
    }

    #[test]
    fn spawning_units_rejects_unknown_original_owner_ids() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let definition = unit(1001, 0, 1);
        assert_eq!(
            world.spawn_unit(
                &definition, GridPoint { x: 1, y: 1 }, PLAYER_NEUTRAL + 1,
            ),
            Err(EngineError::InvalidOwner)
        );
    }

    #[test]
    fn moving_building_preserves_instance_state_and_validates_footprint() {
        let mut world = World::new(10, 10, ResourceBundle {
            wood: 100, ..Default::default()
        }).unwrap();
        let mut factory = building(8, 2, 2, ResourceBundle {
            wood: 10, ..Default::default()
        });
        factory.build_time_seconds = 60;
        let moving_id = world.place_building_at(
            &factory, GridPoint { x: 1, y: 1 }, 0, 100,
        ).unwrap();
        let blocker_id = world.place_building(
            &building(9, 2, 2, ResourceBundle::default()),
            GridPoint { x: 7, y: 7 }, 0,
        ).unwrap();
        let resources_before_move = world.resources;

        world.move_building(moving_id, GridPoint { x: 3, y: 4 }).unwrap();
        let moved = world.buildings.get(&moving_id).unwrap();
        assert_eq!(moved.instance_id, moving_id);
        assert_eq!(moved.definition_id, 8);
        assert_eq!(moved.position, GridPoint { x: 3, y: 4 });
        assert_eq!(moved.construction_started_at, 100);
        assert_eq!(moved.construction_complete_at, 160);
        assert!(moved.construction_xp_pending);
        assert_eq!(moved.last_collected_at, 100);
        assert_eq!(world.resources, resources_before_move);

        assert_eq!(
            world.move_building(moving_id, GridPoint { x: 9, y: 9 }),
            Err(EngineError::OutOfBounds)
        );
        assert_eq!(
            world.move_building(moving_id, GridPoint { x: 7, y: 7 }),
            Err(EngineError::Occupied)
        );
        assert!(world.buildings.contains_key(&blocker_id));
    }

    #[test]
    fn construction_time_overflow_does_not_mutate_world_or_spend_resources() {
        let mut world = World::new(8, 8, ResourceBundle {
            wood: 100, ..Default::default()
        }).unwrap();
        let mut factory = building(2, 2, 2, ResourceBundle {
            wood: 25, ..Default::default()
        });
        factory.build_time_seconds = 5;

        assert_eq!(
            world.place_building_at(
                &factory, GridPoint { x: 1, y: 1 }, 0, u64::MAX - 2,
            ),
            Err(EngineError::TimeOverflow)
        );
        assert!(world.buildings.is_empty());
        assert_eq!(world.resources.wood, 100);
        assert_eq!(world.next_instance_id, 1);
    }

    #[test]
    fn rotated_footprint_is_used_for_collision() {
        let mut world = World::new(10, 10, ResourceBundle::default()).unwrap();
        let long = building(1, 2, 4, ResourceBundle::default());
        world.place_building(&long, GridPoint { x: 1, y: 1 }, 1).unwrap();
        let small = building(2, 1, 1, ResourceBundle::default());
        assert_eq!(world.place_building(&small, GridPoint { x: 4, y: 2 }, 0), Err(EngineError::Occupied));
    }

    #[test]
    fn combat_applies_damage_and_removes_destroyed_buildings() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let fort = building(1, 1, 1, ResourceBundle::default());
        let fort_id = world.place_building(&fort, GridPoint { x: 2, y: 2 }, 0).unwrap();
        let soldier = unit(2, 50, 4);
        let soldier_id = world.spawn_unit(&soldier, GridPoint { x: 2, y: 3 }, 1).unwrap();
        let attacker = world.units.get(&soldier_id).unwrap().clone();
        let event = resolve_attack(&mut world, &attacker, &soldier, fort_id).unwrap();
        assert_eq!(event.damage, 50);
        assert_eq!((event.target_x, event.target_y), (2, 2));
        assert_eq!((event.target_width, event.target_height), (1, 1));
        assert!(!event.target_destroyed);
        let event = resolve_attack(&mut world, &attacker, &soldier, fort_id).unwrap();
        assert!(event.target_destroyed);
        assert!(!world.buildings.contains_key(&fort_id));
    }


    #[test]
    fn unit_spawning_spends_resources_and_rejects_occupied_cells() {
        let mut world = World::new(8, 8, ResourceBundle {
            gold: 100, ..Default::default()
        }).unwrap();
        let barracks = building(1, 2, 2, ResourceBundle::default());
        world.place_building(&barracks, GridPoint { x: 2, y: 2 }, 0).unwrap();
        let soldier = UnitDefinition {
            cost: ResourceBundle { gold: 25, ..Default::default() },
            ..unit(2, 10, 1)
        };
        assert_eq!(
            world.spawn_unit(&soldier, GridPoint { x: 2, y: 3 }, 0),
            Err(EngineError::Occupied)
        );
        let id = world.spawn_unit(&soldier, GridPoint { x: 0, y: 0 }, 0).unwrap();
        assert_eq!(id, 2);
        assert_eq!(world.resources.gold, 75);
        assert_eq!(
            world.spawn_unit(&UnitDefinition {
                cost: ResourceBundle { gold: 100, ..Default::default() },
                ..unit(3, 10, 1)
            }, GridPoint { x: 7, y: 7 }, 0),
            Err(EngineError::InsufficientResources)
        );
    }

    #[test]
    fn hostile_owner_two_units_acquire_nearest_building_while_player_units_do_not() {
        let mut world = World::new(10, 10, ResourceBundle::default()).unwrap();
        let fort = building(1, 1, 1, ResourceBundle::default());
        let first_target = world.place_building(&fort, GridPoint { x: 6, y: 5 }, 0).unwrap();
        let second_target = world.place_building(&fort, GridPoint { x: 2, y: 2 }, 0).unwrap();
        let enemy = unit(2, 10, 1);
        let enemy_id = world.spawn_unit(&enemy, GridPoint { x: 0, y: 2 }, 2).unwrap();
        let friendly_id = world.spawn_unit(&unit(3, 10, 1), GridPoint { x: 0, y: 8 }, 1).unwrap();
        let definitions = [
            (enemy.id, enemy),
            (3, unit(3, 10, 1)),
        ].into_iter().collect();

        advance_simulation_tick(&mut world, &definitions, 500).unwrap();

        assert_eq!(
            world.units[&enemy_id].target_building,
            Some(second_target)
        );
        assert_eq!(world.units[&friendly_id].target_building, None);
        assert_ne!(world.units[&enemy_id].target_building, Some(first_target));
    }

    #[test]
    fn hostile_units_ignore_enemy_and_neutral_buildings_when_selecting_targets() {
        let mut world = World::new(12, 8, ResourceBundle::default()).unwrap();
        let fort = building(1, 1, 1, ResourceBundle::default());
        let enemy_building = world.place_building_for_owner(
            &fort, GridPoint { x: 2, y: 2 }, 0, PLAYER_ENEMY,
        ).unwrap();
        let player_building = world.place_building_for_owner(
            &fort, GridPoint { x: 7, y: 2 }, 0, PLAYER_SELF,
        ).unwrap();
        let neutral_building = world.place_building_for_owner(
            &fort, GridPoint { x: 3, y: 5 }, 0, PLAYER_NEUTRAL,
        ).unwrap();
        let hostile = unit(2, 10, 0);
        let hostile_id = world.spawn_unit(
            &hostile, GridPoint { x: 0, y: 2 }, PLAYER_ENEMY,
        ).unwrap();
        let definitions = [(hostile.id, hostile)].into_iter().collect();

        advance_simulation_tick(&mut world, &definitions, 500).unwrap();

        assert_eq!(world.units[&hostile_id].target_building, Some(player_building));
        assert_ne!(world.units[&hostile_id].target_building, Some(enemy_building));
        assert_ne!(world.units[&hostile_id].target_building, Some(neutral_building));
        let scene = build_render_scene(&world, &[(1, fort)].into_iter().collect(), &definitions);
        assert!(scene.iter().any(|item| item.instance_id == enemy_building
            && item.owner == PLAYER_ENEMY));
        assert!(scene.iter().any(|item| item.instance_id == player_building
            && item.owner == PLAYER_SELF));
        assert!(scene.iter().any(|item| item.instance_id == neutral_building
            && item.owner == PLAYER_NEUTRAL));
    }

    #[test]
    fn hostile_units_replace_stale_enemy_or_neutral_targets() {
        let mut world = World::new(12, 8, ResourceBundle::default()).unwrap();
        let fort = building(1, 1, 1, ResourceBundle::default());
        let enemy_building = world.place_building_for_owner(
            &fort, GridPoint { x: 2, y: 2 }, 0, PLAYER_ENEMY,
        ).unwrap();
        let player_building = world.place_building_for_owner(
            &fort, GridPoint { x: 7, y: 2 }, 0, PLAYER_SELF,
        ).unwrap();
        let hostile = unit(2, 10, 0);
        let hostile_id = world.spawn_unit(
            &hostile, GridPoint { x: 0, y: 2 }, PLAYER_ENEMY,
        ).unwrap();
        world.order_unit_attack(hostile_id, enemy_building).unwrap();
        let definitions = [(hostile.id, hostile)].into_iter().collect();

        advance_simulation_tick(&mut world, &definitions, 500).unwrap();

        assert_eq!(world.units[&hostile_id].target_building, Some(player_building));
    }

    #[test]
    fn ordered_units_move_and_attack_deterministically_until_target_is_destroyed() {
        let mut world = World::new(10, 10, ResourceBundle { gold: 100, ..Default::default() }).unwrap();
        let target = building(1, 1, 1, ResourceBundle::default());
        let target_id = world.place_building(&target, GridPoint { x: 6, y: 5 }, 0).unwrap();
        let soldier = UnitDefinition {
            id: 2,
            name: "Rifle Unit".to_owned(),
            max_health: 50,
            population: 1,
            damage: 50,
            attack_range: 1,
            move_per_tick: 2,
            min_level: 1,
            experience_reward: 0,
            cost: ResourceBundle { gold: 10, ..Default::default() },
            sprite_key: "sprites/rifle.swf".to_owned(),
            is_worker: false,
            is_harvester: false,
        };
        let unit_id = world.spawn_unit(&soldier, GridPoint { x: 0, y: 5 }, 1).unwrap();
        let definitions = [(soldier.id, soldier.clone())].into_iter().collect();
        world.order_unit_attack(unit_id, target_id).unwrap();

        let mut events = Vec::new();
        for _ in 0..8 {
            events.extend(advance_simulation_tick(&mut world, &definitions, 500).unwrap());
            if !world.buildings.contains_key(&target_id) { break; }
        }
        assert_eq!(events.len(), 2);
        assert!(events.last().unwrap().target_destroyed);
        assert!(!world.buildings.contains_key(&target_id));
        assert!(world.tick >= 3);
    }

    #[test]
    fn movement_orders_follow_paths_around_buildings_and_clear_on_arrival() {
        let mut world = World::new(8, 7, ResourceBundle::default()).unwrap();
        let obstacle = building(1, 2, 4, ResourceBundle::default());
        world.place_building(&obstacle, GridPoint { x: 2, y: 1 }, 0).unwrap();
        let soldier = UnitDefinition {
            move_per_tick: 2,
            ..unit(2, 10, 1)
        };
        let unit_id = world.spawn_unit(&soldier, GridPoint { x: 0, y: 3 }, 1).unwrap();
        let definitions = [(soldier.id, soldier.clone())].into_iter().collect();
        world.order_unit_move(unit_id, GridPoint { x: 6, y: 3 }).unwrap();

        for _ in 0..12 {
            advance_simulation_tick(&mut world, &definitions, 500).unwrap();
            let current = world.units.get(&unit_id).unwrap();
            assert!(!(current.position.x >= 2 && current.position.x < 4
                && current.position.y >= 1 && current.position.y < 5));
            if current.movement_target.is_none() { break; }
        }
        let current = world.units.get(&unit_id).unwrap();
        assert_eq!(current.position, GridPoint { x: 6, y: 3 });
        assert_eq!(current.movement_target, None);
    }

    #[test]
    fn new_attack_orders_replace_manual_movement_orders() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let fort = building(1, 1, 1, ResourceBundle::default());
        let fort_id = world.place_building(&fort, GridPoint { x: 5, y: 5 }, 0).unwrap();
        let soldier = unit(2, 10, 1);
        let unit_id = world.spawn_unit(&soldier, GridPoint { x: 0, y: 0 }, 1).unwrap();
        world.order_unit_move(unit_id, GridPoint { x: 3, y: 3 }).unwrap();
        world.order_unit_attack(unit_id, fort_id).unwrap();
        let current = world.units.get(&unit_id).unwrap();
        assert_eq!(current.target_building, Some(fort_id));
        assert_eq!(current.movement_target, None);
    }

    #[test]
    fn buildings_cannot_be_placed_over_units_and_units_cannot_stack() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let soldier = unit(2, 10, 1);
        let first_id = world.spawn_unit(&soldier, GridPoint { x: 3, y: 3 }, 1).unwrap();
        assert_eq!(
            world.spawn_unit(&soldier, GridPoint { x: 3, y: 3 }, 1),
            Err(EngineError::Occupied)
        );
        let house = building(1, 2, 2, ResourceBundle::default());
        assert_eq!(
            world.place_building(&house, GridPoint { x: 2, y: 2 }, 0),
            Err(EngineError::Occupied)
        );
        assert!(world.units.contains_key(&first_id));
    }

    #[test]
    fn units_respect_other_units_and_reserved_move_destinations() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let soldier = unit(2, 10, 1);
        let first = world.spawn_unit(&soldier, GridPoint { x: 0, y: 0 }, 1).unwrap();
        let second = world.spawn_unit(&soldier, GridPoint { x: 1, y: 0 }, 1).unwrap();
        world.order_unit_move(first, GridPoint { x: 4, y: 0 }).unwrap();
        assert_eq!(
            world.order_unit_move(second, GridPoint { x: 4, y: 0 }),
            Err(EngineError::Occupied)
        );
        world.order_unit_move(second, GridPoint { x: 5, y: 0 }).unwrap();
        let path = find_path(&world, GridPoint { x: 1, y: 0 }, GridPoint { x: 5, y: 0 }, 100).unwrap();
        assert!(!path.contains(&GridPoint { x: 4, y: 0 }));
    }

    #[test]
    fn movement_orders_reject_invalid_and_occupied_destinations() {
        let mut world = World::new(6, 6, ResourceBundle::default()).unwrap();
        let fort = building(1, 2, 2, ResourceBundle::default());
        world.place_building(&fort, GridPoint { x: 3, y: 3 }, 0).unwrap();
        let soldier = unit(2, 10, 1);
        let unit_id = world.spawn_unit(&soldier, GridPoint { x: 0, y: 0 }, 1).unwrap();
        assert_eq!(
            world.order_unit_move(unit_id, GridPoint { x: 3, y: 4 }),
            Err(EngineError::Occupied)
        );
        assert_eq!(
            world.order_unit_move(unit_id, GridPoint { x: 6, y: 2 }),
            Err(EngineError::OutOfBounds)
        );
    }

    #[test]
    fn pathfinder_routes_around_building_footprints() {
        let mut world = World::new(5, 5, ResourceBundle::default()).unwrap();
        let obstacle = building(1, 2, 2, ResourceBundle::default());
        world.place_building(&obstacle, GridPoint { x: 1, y: 1 }, 0).unwrap();
        let path = find_path(&world, GridPoint { x: 0, y: 2 }, GridPoint { x: 4, y: 2 }, 100).unwrap();
        assert_eq!(path.first(), Some(&GridPoint { x: 0, y: 2 }));
        assert_eq!(path.last(), Some(&GridPoint { x: 4, y: 2 }));
        assert!(path.iter().all(|point| !(point.x >= 1 && point.x < 3 && point.y >= 1 && point.y < 3)));
    }

    #[test]
    fn pathfinder_keeps_unit_endpoint_exceptions_after_occupancy_indexing() {
        let mut world = World::new(6, 6, ResourceBundle::default()).unwrap();
        let soldier = unit(2, 10, 1);
        let moving = world.spawn_unit(&soldier, GridPoint { x: 0, y: 2 }, PLAYER_SELF).unwrap();
        let other = world.spawn_unit(&soldier, GridPoint { x: 5, y: 5 }, PLAYER_SELF).unwrap();
        world.units.get_mut(&other).unwrap().movement_target =
            Some(GridPoint { x: 5, y: 2 });

        // A unit's own start cell is not treated as a wall, and an occupied
        // movement target remains a valid goal for the unit travelling there.
        let path = find_path(
            &world, GridPoint { x: 0, y: 2 }, GridPoint { x: 5, y: 2 }, 100,
        ).unwrap();
        assert_eq!(path.first(), Some(&GridPoint { x: 0, y: 2 }));
        assert_eq!(path.last(), Some(&GridPoint { x: 5, y: 2 }));
        assert!(world.units.contains_key(&moving));
    }

    #[test]
    fn pathfinder_reports_blocked_route_and_search_limit() {
        let mut world = World::new(3, 3, ResourceBundle::default()).unwrap();
        let wall = building(1, 1, 3, ResourceBundle::default());
        world.place_building(&wall, GridPoint { x: 1, y: 0 }, 0).unwrap();
        assert_eq!(
            find_path(&world, GridPoint { x: 0, y: 1 }, GridPoint { x: 2, y: 1 }, 100),
            Err(EngineError::PathNotFound)
        );
        let open = World::new(8, 8, ResourceBundle::default()).unwrap();
        assert_eq!(
            find_path(&open, GridPoint { x: 0, y: 0 }, GridPoint { x: 7, y: 7 }, 1),
            Err(EngineError::PathSearchLimit)
        );
    }

    #[test]
    fn render_scene_has_stable_depth_order() {
        let mut world = World::new(8, 8, ResourceBundle::default()).unwrap();
        let house = building(1, 1, 1, ResourceBundle::default());
        let soldier = unit(2, 5, 2);
        world.place_building(&house, GridPoint { x: 1, y: 3 }, 0).unwrap();
        world.spawn_unit(&soldier, GridPoint { x: 1, y: 1 }, 0).unwrap();
        let buildings = [(1, house)].into_iter().collect();
        let units = [(2, soldier)].into_iter().collect();
        let scene = build_render_scene(&world, &buildings, &units);
        assert_eq!(scene.len(), 2);
        assert_eq!(scene[0].world_y, 1.0);
        assert_eq!(scene[1].world_y, 3.0);
    }
}
