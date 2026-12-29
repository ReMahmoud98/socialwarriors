//! High-level native gameplay session shared by the C ABI and Android host.

use crate::{
    advance_simulation_tick, build_render_scene, CatalogError, CombatEvent, EngineError,
    GridPoint, NativeCatalog, ResourceBundle, RenderItem, SaveError, World,
};
use serde::Serialize;

const MAX_PATH_EXPANSIONS_PER_TICK: usize = 4096;

pub struct NativeSession {
    world: World,
    catalog: NativeCatalog,
    last_combat_events: Vec<CombatEvent>,
}

#[derive(Serialize)]
struct SessionSnapshot<'a> {
    schema_version: u32,
    tick: u64,
    width: u16,
    height: u16,
    resources: ResourceBundle,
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
        let world = crate::decode_save(save_json).map_err(SessionError::Save)?;
        Ok(Self { world, catalog, last_combat_events: Vec::new() })
    }

    pub fn place_building(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        rotation_quadrants: u8,
    ) -> Result<u64, SessionError> {
        let definition = self.catalog.buildings.get(&definition_id)
            .ok_or(SessionError::BuildingDefinitionMissing)?;
        self.world.place_building(definition, position, rotation_quadrants)
            .map_err(SessionError::Engine)
    }

    pub fn spawn_unit(
        &mut self,
        definition_id: i64,
        position: GridPoint,
        owner: u8,
    ) -> Result<u64, SessionError> {
        let definition = self.catalog.units.get(&definition_id)
            .ok_or(SessionError::UnitDefinitionMissing)?;
        self.world.spawn_unit(definition, position, owner).map_err(SessionError::Engine)
    }

    pub fn order_unit_move(
        &mut self,
        unit_id: u64,
        target: GridPoint,
    ) -> Result<(), SessionError> {
        self.world.order_unit_move(unit_id, target).map_err(SessionError::Engine)
    }

    pub fn order_unit_attack(
        &mut self,
        unit_id: u64,
        target_building_id: u64,
    ) -> Result<(), SessionError> {
        self.world.order_unit_attack(unit_id, target_building_id).map_err(SessionError::Engine)
    }

    pub fn advance_tick(&mut self) -> Result<&[CombatEvent], SessionError> {
        self.last_combat_events = advance_simulation_tick(
            &mut self.world,
            &self.catalog.units,
            MAX_PATH_EXPANSIONS_PER_TICK,
        ).map_err(SessionError::Engine)?;
        Ok(&self.last_combat_events)
    }

    pub fn save_json(&self) -> Result<String, SessionError> {
        crate::encode_save(&self.world).map_err(SessionError::Save)
    }

    pub fn snapshot_json(&self) -> Result<Vec<u8>, SessionError> {
        let items = build_render_scene(
            &self.world,
            &self.catalog.buildings,
            &self.catalog.units,
        );
        let snapshot = SessionSnapshot {
            schema_version: 1,
            tick: self.world.tick,
            width: self.world.width,
            height: self.world.height,
            resources: self.world.resources,
            items: &items,
            combat_events: &self.last_combat_events,
        };
        serde_json::to_vec(&snapshot).map_err(SessionError::SnapshotJson)
    }

    pub fn tick(&self) -> u64 { self.world.tick }
}

    #[cfg(test)]
    mod tests {
        use super::*;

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
        fn session_uses_preserved_catalogue_and_orders_real_units() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            let building_id = session.place_building(1, GridPoint { x: 2, y: 2 }, 0).unwrap();
            let unit_id = session.spawn_unit(1002, GridPoint { x: 0, y: 0 }, 1).unwrap();
            session.order_unit_move(unit_id, GridPoint { x: 8, y: 8 }).unwrap();
            session.advance_tick().unwrap();
            assert_eq!(session.tick(), 1);

            let snapshot: serde_json::Value =
                serde_json::from_slice(&session.snapshot_json().unwrap()).unwrap();
            assert_eq!(snapshot["schema_version"], 1);
            assert_eq!(snapshot["tick"], 1);
            assert_eq!(snapshot["items"].as_array().unwrap().len(), 2);
            assert!(building_id > 0 && unit_id > 0);
        }

        #[test]
        fn session_save_restores_catalogue_and_live_world() {
            let mut session = NativeSession::new(12, 12, rich_resources()).unwrap();
            session.place_building(1, GridPoint { x: 3, y: 3 }, 0).unwrap();
            session.spawn_unit(1002, GridPoint { x: 0, y: 0 }, 1).unwrap();
            let save = session.save_json().unwrap();

            let restored = NativeSession::from_save(&save).unwrap();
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
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SessionError {}
