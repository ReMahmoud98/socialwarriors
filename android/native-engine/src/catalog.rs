//! Imports the preserved Social Wars item catalogue into native definitions.
//! Input must be the fully patched 1.5.4 catalogue produced by the preservation data pipeline.

use crate::{BuildingDefinition, ResourceBundle, UnitDefinition};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct NativeCatalog {
    pub buildings: BTreeMap<i64, BuildingDefinition>,
    pub units: BTreeMap<i64, UnitDefinition>,
}

impl NativeCatalog {
    pub fn from_json(input: &str) -> Result<Self, CatalogError> {
        let root: Value = serde_json::from_str(input)
            .map_err(|error| CatalogError::InvalidJson(error.to_string()))?;
        let items = root.get("items").and_then(Value::as_array)
            .ok_or(CatalogError::MissingItems)?;
        let mut catalog = Self::default();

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
            let health = number(item.get("life"))
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| *value > 0)
                .ok_or(CatalogError::MissingField { index, field: "life" })?;

            if kind == "b" {
                let width = positive_u16(item.get("width"))
                    .ok_or(CatalogError::MissingField { index, field: "width" })?;
                let height = positive_u16(item.get("height"))
                    .ok_or(CatalogError::MissingField { index, field: "height" })?;
                let definition = BuildingDefinition {
                    id, name, width, height, max_health: health, cost, sprite_key,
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
                let definition = UnitDefinition {
                    id, name, max_health: health, damage, attack_range,
                    move_per_tick, cost, sprite_key,
                };
                if catalog.units.insert(id, definition).is_some() {
                    return Err(CatalogError::DuplicateId { id, kind: "unit" });
                }
            }
        }

        if catalog.buildings.is_empty() || catalog.units.is_empty() {
            return Err(CatalogError::NoUsableDefinitions);
        }
        Ok(catalog)
    }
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
    MissingItems,
    MissingField { index: usize, field: &'static str },
    InvalidCost { index: usize, reason: String },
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
        let tank = catalog.units.get(&1002).unwrap();
        assert_eq!((tank.damage, tank.attack_range, tank.move_per_tick), (18, 8, 6));
        assert_eq!(tank.cost.gold, 300);
        assert_eq!(tank.cost.oil, 600);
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
