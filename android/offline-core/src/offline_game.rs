//! Offline single-player command adapter for the original Social Wars Flash client.
//!
//! The Flash movie still performs its own presentation and battle simulation. This
//! module owns all durable state changes locally: empire construction, unit storage,
//! research, rewards, quest results, battle losses, and progression. Network-only
//! features (Facebook, alliances, remote gifts, live auctions) are deliberately not
//! simulated. Unknown commands are reported instead of being silently fabricated.

use crate::catalog::GameCatalog;
use crate::protocol::{CommandBatchResult, FlashCommandBatch, PlayerSnapshot};
use crate::{LegacySave, ResourceDelta};
use serde_json::{json, Map, Value};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct OfflineGame {
    save: LegacySave,
    catalog: GameCatalog,
}

impl OfflineGame {
    pub fn new(save: LegacySave, catalog: GameCatalog) -> Self {
        Self { save, catalog }
    }

    pub fn from_json(save_json: &str, catalog_json: &str) -> Result<Self, String> {
        Ok(Self {
            save: LegacySave::from_json(save_json)?,
            catalog: GameCatalog::from_json(catalog_json)?,
        })
    }

    pub fn from_json_with_patches(
        save_json: &str,
        catalog_json: &str,
        patches: &[&str],
    ) -> Result<Self, String> {
        Ok(Self {
            save: LegacySave::from_json(save_json)?,
            catalog: GameCatalog::from_json_with_patches(catalog_json, patches)?,
        })
    }

    pub fn new_village(
        initial_village_json: &str,
        catalog_json: &str,
        local_player_id: &str,
        timestamp: i64,
    ) -> Result<Self, String> {
        Ok(Self {
            save: LegacySave::from_initial_template(
                initial_village_json,
                local_player_id,
                timestamp,
            )?,
            catalog: GameCatalog::from_json(catalog_json)?,
        })
    }

    pub fn save(&self) -> &LegacySave {
        &self.save
    }

    pub fn catalog(&self) -> &GameCatalog {
        &self.catalog
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.save.write_atomic(path)
    }

    pub fn player_snapshot(&self, timestamp: i64) -> Result<PlayerSnapshot, String> {
        crate::protocol::player_snapshot(&self.save, timestamp)
    }

    /// Apply the small time-based resets performed by the original local server
    /// whenever the active empire is loaded, then return its current snapshot.
    pub fn prepare_player_snapshot(&mut self, timestamp: i64) -> Result<PlayerSnapshot, String> {
        let root = self.save.as_value_mut();
        let player = root
            .get_mut("playerInfo")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "save playerInfo must be an object".to_owned())?;
        player.insert("last_logged_in".to_owned(), json!(timestamp));

        let maps = root
            .get_mut("maps")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| "save maps must be an array".to_owned())?;
        for (index, map) in maps.iter_mut().enumerate() {
            let map = map
                .as_object_mut()
                .ok_or_else(|| format!("map {index} must be an object"))?;
            let last_trade = map
                .get("timestampLastTrade")
                .and_then(as_i64)
                .unwrap_or(0);
            if timestamp.div_euclid(86_400) != last_trade.div_euclid(86_400) {
                map.insert("numTradesDone".to_owned(), json!(0));
            }
        }

        let private = root
            .get_mut("privateState")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| "save privateState must be an object".to_owned())?;
        if let Some(last_reset) = private.get("timeStampDartsReset").and_then(as_i64) {
            let adjusted_last = last_reset.saturating_add(259_200);
            let adjusted_now = timestamp.saturating_add(259_200);
            if adjusted_now.div_euclid(604_800) != adjusted_last.div_euclid(604_800) {
                private.insert("timeStampDartsReset".to_owned(), json!(0));
            }
        }

        crate::protocol::player_snapshot(&self.save, timestamp)
    }

    /// Apply a Flash command batch in order. Each row is staged against a cloned
    /// save; a malformed row never leaves half-applied resource or map changes.
    pub fn apply_command_batch(
        &mut self,
        batch: &FlashCommandBatch,
        timestamp: i64,
    ) -> CommandBatchResult {
        let mut result = CommandBatchResult::default();

        for (command_index, row) in batch.commands.iter().enumerate() {
            result.processed += 1;
            if row.len() < 4 {
                result.errors.push(format!(
                    "Command {command_index}: expected four command fields"
                ));
                continue;
            }

            let command_name = match row.get(1).and_then(Value::as_str) {
                Some(name) => name,
                None => {
                    result.errors.push(format!(
                        "Command {command_index}: command name is missing"
                    ));
                    continue;
                }
            };
            let map_index = match as_usize(&row[0]) {
                Some(index) => index,
                None => {
                    result.errors.push(format!(
                        "Command {command_index}: map index is invalid"
                    ));
                    continue;
                }
            };
            let args = row.get(2).and_then(Value::as_array);
            let resource_values = row.get(3).and_then(Value::as_array);
            let delta = parse_resource_delta(resource_values);

            // The original Python server applied the resource delta before it
            // dispatched the command name. Preserve that behaviour even when
            // an online-only command itself is not emulated offline.
            if !is_supported_command(command_name) {
                let mut staged = self.save.clone();
                match staged.apply_resource_delta(map_index, delta) {
                    Ok(()) => {
                        self.save = staged;
                        result.unsupported += 1;
                    }
                    Err(error) => result.errors.push(format!(
                        "Command {command_index} ({command_name}) resources: {error}"
                    )),
                }
                continue;
            }

            let mut staged = self.save.clone();
            let applied = staged
                .apply_resource_delta(map_index, delta)
                .and_then(|()| {
                    apply_supported_command(
                        &mut staged,
                        &self.catalog,
                        map_index,
                        command_name,
                        args,
                        timestamp,
                    )
                });

            match applied {
                Ok(()) => {
                    self.save = staged;
                    result.applied += 1;
                }
                Err(error) => result.errors.push(format!(
                    "Command {command_index} ({command_name}): {error}"
                )),
            }
        }

        result
    }
}

fn is_supported_command(name: &str) -> bool {
    matches!(
        name,
        "buy"
            | "complete_tutorial"
            | "set_goals"
            | "complete_goal"
            | "level_up"
            | "set_quest_var"
            | "move"
            | "collect"
            | "sell"
            | "kill"
            | "kill_iid"
            | "batch_remove"
            | "orient"
            | "expand"
            | "store_item"
            | "place_stored_item"
            | "sell_stored_item"
            | "store_add_items"
            | "next_research_step"
            | "research_buy_step_cash"
            | "next_research_item"
            | "reset_research_item"
            | "add_xp_unit"
            | "weekly_reward"
            | "push_unit"
            | "pop_unit"
            | "activate"
            | "collect_mission"
            | "win_daily_bonus"
            | "trade_resource"
            | "buy_stored_item_cash"
            | "unit_collections_completed"
            | "add_inventory_item"
            | "remove_inventory_item"
            | "complete_collection"
            | "add_click"
            | "activate_item_click"
            | "buy_si_help"
            | "finish_si"
            | "darts_reset"
            | "darts_new_free"
            | "darts_shoot_balloon"
            | "buy_premium_account"
            | "resurrect_hero"
            | "set_resource_allies"
            | "buy_mana_new"
            | "buy_magic"
            | "use_magic"
            | "push_queue_unit"
            | "push_queue_unit2"
            | "pop_queue_unit"
            | "buy_offer_pack"
            | "buy_powerups"
            | "soulmixer_speedup"
            | "admin_set_quest_rank"
            | "end_quest"
            | "end_attack"
            | "rt_open_graph_unit"
            | "first_time_marketplace"
            | "fast_forward"
            | "flash_debug"
            | "ping"
            | "set_variables"
    )
}

fn apply_supported_command(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    map_index: usize,
    name: &str,
    args: Option<&Vec<Value>>,
    timestamp: i64,
) -> Result<(), String> {
    let args = args.ok_or_else(|| "command arguments must be an array".to_owned())?;

    match name {
        "buy" => {
            require_args(args, 8)?;
            place_catalog_item(
                save,
                catalog,
                map_index,
                arg_u64(args, 0)?,
                arg_i64(args, 1)?,
                arg_i64(args, 2)?,
                arg_i64(args, 3)?,
                timestamp,
                arg_i64(args, 5)?,
                arg_i64(args, 4)?,
            )
        }
        "move" => {
            require_args(args, 3)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            save.move_item(map_index, index, arg_i64(args, 1)?, arg_i64(args, 2)?)
        }
        "collect" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            if tuple.len() < 8 {
                return Err("map item tuple is incomplete".to_owned());
            }
            tuple[3] = json!(timestamp);
            Ok(())
        }
        "sell" => {
            require_args(args, 2)?;
            let index = arg_u64(args, 0)?;
            let reason = args[1].as_str().unwrap_or_default();
            require_existing_item(save, catalog, map_index, index)?;
            if reason == "KILL" {
                let item = get_map_item(save, map_index, index)?;
                record_dead_hero(save, catalog, &item)?;
            }
            save.remove_item(map_index, index).map(|_| ())
        }
        "kill" => {
            require_args(args, 2)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            save.remove_item(map_index, index).map(|_| ())
        }
        "kill_iid" => {
            require_args(args, 2)?;
            let _item_id = arg_i64(args, 0)?;
            Ok(())
        }
        "batch_remove" => {
            require_args(args, 1)?;
            let indices = parse_json_argument(&args[0])?;
            let values = indices
                .as_array()
                .ok_or_else(|| "batch_remove expects an array of map indices".to_owned())?;
            for value in values {
                let index = value
                    .as_u64()
                    .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
                    .ok_or_else(|| "batch_remove contains an invalid map index".to_owned())?;
                save.remove_item(map_index, index)?;
            }
            Ok(())
        }
        "orient" => {
            require_args(args, 2)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            save.rotate_item(map_index, index, arg_i64(args, 1)?)
        }
        "expand" => {
            require_args(args, 1)?;
            let expansion = arg_i64(args, 0)?;
            let map = map_mut(save, map_index)?;
            let expansions = map
                .get_mut("expansions")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "map expansions must be an array".to_owned())?;
            if !expansions.iter().any(|entry| as_i64(entry) == Some(expansion)) {
                expansions.push(json!(expansion));
            }
            Ok(())
        }
        "store_item" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            save.store_item(map_index, index).map(|_| ())
        }
        "place_stored_item" => {
            require_args(args, 8)?;
            let index = arg_u64(args, 0)?;
            let item_id = arg_i64(args, 1)?;
            // The preserved server calls map_add_item with its default owner (1)
            // for this command, even though an owner argument is also present.
            place_from_store(
                save,
                catalog,
                map_index,
                index,
                item_id,
                arg_i64(args, 2)?,
                arg_i64(args, 3)?,
                timestamp,
                arg_i64(args, 5)?,
                1,
            )
        }
        "sell_stored_item" => {
            require_args(args, 1)?;
            remove_store_item(save, map_index, arg_i64(args, 0)?, 1)
        }
        "store_add_items" => {
            require_args(args, 1)?;
            let ids = parse_json_argument(&args[0])?;
            let ids = ids
                .as_array()
                .ok_or_else(|| "store_add_items expects an ID array".to_owned())?;
            for value in ids {
                let item_id = as_i64(value)
                    .ok_or_else(|| "store_add_items contains an invalid item ID".to_owned())?;
                require_catalog_item(catalog, item_id)?;
            }
            for value in ids {
                add_store_item(save, map_index, as_i64(value).unwrap_or_default(), 1)?;
            }
            Ok(())
        }
        "complete_tutorial" => {
            require_args(args, 1)?;
            let step = arg_i64(args, 0)?;
            if step >= 25 || step == 15 {
                player_info_mut(save)?
                    .insert("completed_tutorial".to_owned(), json!(1));
            }
            Ok(())
        }
        "set_goals" => {
            require_args(args, 2)?;
            let goal_index = arg_usize(args, 0)?;
            let progress = parse_json_argument(&args[1])?;
            set_goal_progress(save, catalog, goal_index, progress)
        }
        "complete_goal" => {
            require_args(args, 1)?;
            // Completion state is driven by the game's goal list; the original
            // server's complete_goal command itself is intentionally a no-op.
            Ok(())
        }
        "level_up" => {
            require_args(args, 1)?;
            map_mut(save, map_index)?
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?
                .insert("level".to_owned(), json!(arg_i64(args, 0)?));
            Ok(())
        }
        "set_quest_var" => {
            require_args(args, 2)?;
            let key = args[0]
                .as_str()
                .ok_or_else(|| "quest variable name must be text".to_owned())?;
            if key == "idSimpleChapter" {
                return Ok(());
            }
            let value = args[1].clone();
            let map = map_mut(save, map_index)?;
            let object = map
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?;
            if key == "id" {
                object.insert("idCurrentMission".to_owned(), value.clone());
            }
            let vars = object
                .entry("currentQuestVars".to_owned())
                .or_insert_with(|| json!({}));
            if vars.is_null() {
                *vars = json!({});
            }
            vars.as_object_mut()
                .ok_or_else(|| "currentQuestVars must be an object".to_owned())?
                .insert(key.to_owned(), value);
            Ok(())
        }
        "next_research_step" => {
            require_args(args, 1)?;
            let research_type = arg_usize(args, 0)?;
            increment_array_value(save, "researchStepNumber", research_type, 1)?;
            set_array_value(save, "timeStampDoResearch", research_type, json!(timestamp))
        }
        "research_buy_step_cash" => {
            require_args(args, 2)?;
            let research_type = arg_usize(args, 1)?;
            set_array_value(save, "timeStampDoResearch", research_type, json!(0))
        }
        "next_research_item" => {
            require_args(args, 1)?;
            let research_type = arg_usize(args, 0)?;
            increment_array_value(save, "researchItemNumber", research_type, 1)?;
            set_array_value(save, "researchStepNumber", research_type, json!(0))?;
            set_array_value(save, "timeStampDoResearch", research_type, json!(0))
        }
        "reset_research_item" => {
            require_args(args, 1)?;
            let research_type = arg_usize(args, 0)?;
            set_array_value(save, "researchItemNumber", research_type, json!(0))?;
            set_array_value(save, "researchStepNumber", research_type, json!(0))?;
            set_array_value(save, "timeStampDoResearch", research_type, json!(0))
        }
        "add_xp_unit" => {
            require_args(args, 2)?;
            let index = arg_u64(args, 0)?;
            let xp = arg_i64(args, 1)?;
            let item = map_item_mut(save, map_index, index)?;
            let tuple = item
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            let attributes = tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map item attributes must be an object".to_owned())?;
            let current = attributes.get("xp").and_then(as_i64).unwrap_or(0);
            attributes.insert("xp".to_owned(), json!(current.saturating_add(xp)));
            Ok(())
        }
        "weekly_reward" => {
            if args.len() > 4 {
                require_args(args, 5)?;
                place_catalog_item(
                    save,
                    catalog,
                    map_index,
                    arg_u64(args, 0)?,
                    arg_i64(args, 1)?,
                    arg_i64(args, 2)?,
                    arg_i64(args, 3)?,
                    timestamp,
                    0,
                    arg_i64(args, 4)?,
                )?;
            }
            let private = private_state_mut(save)?;
            private.insert("timeStampMondayBonus".to_owned(), json!(timestamp));
            let current = private
                .get("weeklyRewardIndex")
                .and_then(as_i64)
                .unwrap_or(0);
            let length = catalog.weekly_reward_length().max(1) as i64;
            private.insert("weeklyRewardIndex".to_owned(), json!((current + 1).rem_euclid(length)));
            Ok(())
        }
        "push_unit" => {
            require_args(args, 2)?;
            let unit_index = arg_u64(args, 0)?;
            let building_index = arg_u64(args, 1)?;
            get_map_item(save, map_index, unit_index)?;
            get_map_item(save, map_index, building_index)?;
            let unit = save.remove_item(map_index, unit_index)?;
            let building = map_item_mut(save, map_index, building_index)?;
            let tuple = building
                .as_array_mut()
                .ok_or_else(|| "building map item must be an array".to_owned())?;
            let stored = tuple
                .get_mut(5)
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "building unit store must be an array".to_owned())?;
            stored.push(unit);
            tuple[3] = json!(timestamp);
            Ok(())
        }
        "pop_unit" => {
            require_args(args, 7)?;
            let building_index = arg_u64(args, 0)?;
            let unit_index = arg_u64(args, 1)?;
            let item_id = arg_i64(args, 2)?;
            get_map_item(save, map_index, building_index)?;
            if get_map_item_optional(save, map_index, unit_index).is_some() {
                return Err(format!("map item index {unit_index} is already occupied"));
            }
            let building = map_item_mut(save, map_index, building_index)?;
            let building_tuple = building
                .as_array_mut()
                .ok_or_else(|| "building map item must be an array".to_owned())?;
            let stored = building_tuple
                .get_mut(5)
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "building unit store must be an array".to_owned())?;
            let position = stored.iter().position(|unit| {
                unit.as_array()
                    .and_then(|tuple| tuple.first())
                    .and_then(as_i64)
                    == Some(item_id)
            }).ok_or_else(|| format!("unit {item_id} was not found in the building"))?;
            let mut unit = stored.remove(position);
            let tuple = unit
                .as_array_mut()
                .ok_or_else(|| "stored unit must be an array".to_owned())?;
            if tuple.len() < 8 {
                return Err("stored unit tuple is incomplete".to_owned());
            }
            tuple[0] = json!(item_id);
            tuple[1] = json!(arg_i64(args, 3)?);
            tuple[2] = json!(arg_i64(args, 4)?);
            tuple[7] = json!(arg_i64(args, 5)?);
            let map = map_mut(save, map_index)?;
            let items = map
                .get_mut("items")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map items must be an object".to_owned())?;
            items.insert(unit_index.to_string(), unit);
            Ok(())
        }
        "activate" => {
            require_args(args, 2)?;
            let index = arg_u64(args, 0)?;
            require_existing_item(save, catalog, map_index, index)?;
            let activation = arg_i64(args, 1)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            if tuple.len() < 8 {
                return Err("map item tuple is incomplete".to_owned());
            }
            tuple[3] = json!(timestamp);
            if activation > 0 {
                tuple[6]
                    .as_object_mut()
                    .ok_or_else(|| "map item attributes must be an object".to_owned())?
                    .insert("cp".to_owned(), json!(activation));
            } else {
                tuple[6] = json!({});
            }
            Ok(())
        }
        "collect_mission" => {
            require_args(args, 1)?;
            let mut mission = arg_i64(args, 0)?;
            if mission > 99 {
                mission = 1;
            }
            let object = map_mut(save, map_index)?
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?;
            object.insert("idCurrentMission".to_owned(), json!(mission.to_string()));
            object.insert("timestampLastChapter".to_owned(), json!(timestamp));
            object.insert("currentQuestVars".to_owned(), json!({}));
            Ok(())
        }
        "win_daily_bonus" => {
            require_args(args, 2)?;
            let item_id = arg_i64(args, 0)?;
            let mut next_id = arg_i64(args, 1)?.saturating_add(1);
            if next_id > 5 {
                next_id = 1;
            }
            if item_id > 0 {
                require_catalog_item(catalog, item_id)?;
                add_store_item(save, map_index, item_id, 1)?;
                bought_unit_add(save, item_id)?;
            }
            let private = private_state_mut(save)?;
            private.insert("timestampLastBonus".to_owned(), json!(timestamp));
            private.insert("bonusNextId".to_owned(), json!(next_id));
            Ok(())
        }
        "trade_resource" => {
            let object = map_mut(save, map_index)?
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?;
            let current = object.get("numTradesDone").and_then(as_i64).unwrap_or(0);
            object.insert("numTradesDone".to_owned(), json!((current + 1).min(20)));
            object.insert("timestampLastTrade".to_owned(), json!(timestamp));
            Ok(())
        }
        "buy_stored_item_cash" => {
            require_args(args, 1)?;
            let item_id = arg_i64(args, 0)?;
            require_catalog_item(catalog, item_id)?;
            bought_unit_add(save, item_id)?;
            add_store_item(save, map_index, item_id, 1)
        }
        "unit_collections_completed" => {
            require_args(args, 1)?;
            append_unique(
                private_state_mut(save)?,
                "unitCollectionsCompleted",
                json!(arg_i64(args, 0)?),
            )
        }
        "add_inventory_item" | "remove_inventory_item" => {
            require_args(args, 2)?;
            change_inventory(
                save,
                arg_i64(args, 0)?,
                arg_i64(args, 1)?.max(0),
                name == "add_inventory_item",
            )
        }
        "complete_collection" => {
            require_args(args, 2)?;
            let collection_id = arg_usize(args, 0)?;
            let prize = catalog
                .collection_prize(collection_id)
                .ok_or_else(|| format!("collection {collection_id} is not in the catalogue"))?;
            let prize = prize
                .as_object()
                .ok_or_else(|| "collection prize must be an item-quantity object".to_owned())?;
            for (item_id, quantity) in prize {
                let item_id = item_id
                    .parse::<i64>()
                    .map_err(|_| "collection prize contains an invalid item ID".to_owned())?;
                let quantity = as_i64(quantity)
                    .ok_or_else(|| "collection prize contains an invalid quantity".to_owned())?;
                add_store_item(save, map_index, item_id, quantity)?;
            }
            let private = private_state_mut(save)?;
            append_unique(private, "collections", json!(collection_id as i64))
        }
        "add_click" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            let attributes = tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map item attributes must be an object".to_owned())?;
            let clicks = attributes.get("nc").and_then(as_i64).unwrap_or(0);
            attributes.insert("nc".to_owned(), json!(clicks.saturating_add(1)));
            Ok(())
        }
        "activate_item_click" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map item attributes must be an object".to_owned())?
                .remove("nc");
            Ok(())
        }
        "buy_si_help" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            let attributes = tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map item attributes must be an object".to_owned())?;
            match attributes.get_mut("si").and_then(Value::as_array_mut) {
                Some(queue) => queue.push(json!(0)),
                None => { attributes.insert("si".to_owned(), json!([0])); }
            }
            Ok(())
        }
        "finish_si" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "map item must be an array".to_owned())?;
            tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map item attributes must be an object".to_owned())?
                .remove("si");
            Ok(())
        }
        "darts_reset" => {
            require_args(args, 1)?;
            let private = private_state_mut(save)?;
            private.insert("dartsRandomSeed".to_owned(), args[0].clone());
            private.insert("dartsBalloonsShot".to_owned(), json!([]));
            private.insert("dartsHasFree".to_owned(), json!(true));
            private.insert("dartsGotExtra".to_owned(), json!(false));
            private.insert("timeStampDartsReset".to_owned(), json!(timestamp));
            private.insert("timeStampDartsNewFree".to_owned(), json!(timestamp));
            Ok(())
        }
        "darts_new_free" => {
            let private = private_state_mut(save)?;
            private.insert("dartsHasFree".to_owned(), json!(true));
            private.insert("timeStampDartsNewFree".to_owned(), json!(timestamp));
            Ok(())
        }
        "darts_shoot_balloon" => {
            require_args(args, 2)?;
            let private = private_state_mut(save)?;
            let targets = private
                .get_mut("dartsBalloonsShot")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| "dartsBalloonsShot must be an array".to_owned())?;
            if !targets.contains(&args[0]) {
                targets.push(args[0].clone());
            }
            private.insert("dartsHasFree".to_owned(), json!(false));
            private.insert("timeStampDartsNewFree".to_owned(), json!(timestamp));
            if args[1].as_bool().unwrap_or(false) {
                private.insert("dartsGotExtra".to_owned(), json!(true));
            }
            Ok(())
        }
        "buy_premium_account" => {
            require_args(args, 1)?;
            let days = catalog.premium_days(arg_usize(args, 0)?);
            let private = private_state_mut(save)?;
            let current_end = private
                .get("timeStampEndPremium")
                .and_then(as_i64)
                .unwrap_or(0);
            let new_end = if timestamp >= current_end {
                timestamp.saturating_add(days.saturating_mul(86_400))
            } else {
                current_end.saturating_add(days.saturating_mul(86_400))
            };
            private.insert("timeStampEndPremium".to_owned(), json!(new_end));
            Ok(())
        }
        "resurrect_hero" => {
            require_args(args, 5)?;
            let index = arg_u64(args, 0)?;
            let item_id = arg_i64(args, 1)?;
            require_catalog_item(catalog, item_id)?;
            let key = item_id.to_string();
            let dead = private_state_mut(save)?
                .get_mut("deadHeroes")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "deadHeroes must be an object".to_owned())?;
            let count = dead.get(&key).and_then(as_i64).unwrap_or(0);
            if count <= 0 {
                return Err(format!("no dead hero {item_id} is available to resurrect"));
            }
            if count == 1 { dead.remove(&key); } else { dead.insert(key, json!(count - 1)); }
            place_catalog_item(
                save,
                catalog,
                map_index,
                index,
                item_id,
                arg_i64(args, 2)?,
                arg_i64(args, 3)?,
                timestamp,
                0,
                1,
            )
        }
        "set_resource_allies" => {
            require_args(args, 2)?;
            let resource = args[0].clone();
            let index = arg_u64(args, 1)?;
            if get_map_item_optional(save, map_index, index).is_some() {
                let item = map_item_mut(save, map_index, index)?
                    .as_array_mut()
                    .ok_or_else(|| "map item must be an array".to_owned())?;
                item[3] = json!(timestamp);
                item.get_mut(6)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| "map item attributes must be an object".to_owned())?
                    .remove("si");
            }
            map_mut(save, map_index)?
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?
                .insert("resourceAlliesMarket".to_owned(), resource);
            Ok(())
        }
        "buy_mana_new" | "buy_powerups" | "first_time_marketplace" | "set_variables" | "ping" => {
            // The original local server did not mutate durable state for these
            // commands (first-time-marketplace only logged that it was seen).
            if name == "first_time_marketplace" {
                private_state_mut(save)?.insert("marketPlaceFirstTime".to_owned(), json!(true));
            }
            Ok(())
        }
        "buy_magic" => {
            require_args(args, 1)?;
            let magic_id = arg_i64(args, 0)?.to_string();
            let magics = private_state_mut(save)?
                .get_mut("magics")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "magics must be an object".to_owned())?;
            let current = magics.get(&magic_id).and_then(as_i64);
            // Legacy behaviour: first purchase starts at zero; later purchases
            // add up to 50, using the current count plus one as the increment.
            let next = current
                .map(|value| value.saturating_add(value.saturating_add(1).min(50)))
                .unwrap_or(0);
            magics.insert(magic_id, json!(next));
            Ok(())
        }
        "use_magic" => {
            require_args(args, 1)?;
            let magic_id = arg_i64(args, 0)?.to_string();
            let magics = private_state_mut(save)?
                .get_mut("magics")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "magics must be an object".to_owned())?;
            let current = magics.get(&magic_id).and_then(as_i64);
            // The original command records one use, capped at 50. A missing
            // entry is initialised to zero, matching the preservation server.
            let next = current.map(|value| value.saturating_add(1).min(50)).unwrap_or(0);
            magics.insert(magic_id, json!(next));
            Ok(())
        }
        "push_queue_unit" => {
            require_args(args, 1)?;
            update_training_queue(save, map_index, arg_u64(args, 0)?, timestamp, None, true)
        }
        "push_queue_unit2" => {
            require_args(args, 2)?;
            update_training_queue(
                save,
                map_index,
                arg_u64(args, 0)?,
                timestamp,
                Some(arg_i64(args, 1)?),
                true,
            )
        }
        "pop_queue_unit" => {
            require_args(args, 1)?;
            update_training_queue(save, map_index, arg_u64(args, 0)?, timestamp, None, false)
        }
        "buy_offer_pack" => {
            require_args(args, 2)?;
            let items = parse_json_argument(&args[1])?;
            let ids = items
                .as_array()
                .ok_or_else(|| "offer pack item list must be an array".to_owned())?;
            for value in ids {
                let item_id = as_i64(value)
                    .ok_or_else(|| "offer pack contains an invalid item ID".to_owned())?;
                require_catalog_item(catalog, item_id)?;
            }
            for value in ids {
                add_store_item(save, map_index, as_i64(value).unwrap_or_default(), 1)?;
            }
            Ok(())
        }
        "soulmixer_speedup" => {
            require_args(args, 1)?;
            let index = arg_u64(args, 0)?;
            let tuple = map_item_mut(save, map_index, index)?
                .as_array_mut()
                .ok_or_else(|| "Atom Fusion map item must be an array".to_owned())?;
            tuple
                .get_mut(6)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "Atom Fusion attributes must be an object".to_owned())?
                .insert("ts".to_owned(), json!(0));
            Ok(())
        }
        "admin_set_quest_rank" => {
            require_args(args, 2)?;
            let quest_index = arg_i64(args, 0)?;
            let difficulty = arg_i64(args, 1)?.clamp(1, 3);
            private_state_mut(save)?
                .get_mut("questsRank")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "questsRank must be an object".to_owned())?
                .insert(quest_index.to_string(), json!(difficulty));
            Ok(())
        }
        "end_quest" => {
            require_args(args, 1)?;
            let response = parse_json_argument(&args[0])?;
            let quest_id = response
                .get("quest_id")
                .filter(|value| !value.is_null())
                .map(value_to_key)
                .ok_or_else(|| "end_quest result does not include quest_id".to_owned())?;
            let units = response
                .get("units")
                .and_then(Value::as_array)
                .ok_or_else(|| "end_quest result does not include a units array".to_owned())?;
            apply_battle_losses(save, catalog, map_index, units)?;
            let map = map_mut(save, map_index)?;
            let quest_times = map
                .get_mut("questTimes")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| "map questTimes must be an object".to_owned())?;
            quest_times.insert(quest_id, json!(timestamp));
            Ok(())
        }
        "end_attack" => {
            require_args(args, 2)?;
            let response = parse_json_argument(&args[0])?;
            let attacker_units = response
                .get("attacker_units")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            apply_battle_losses(save, catalog, map_index, attacker_units)
        }
        "rt_open_graph_unit" => {
            require_args(args, 1)?;
            append_unique(
                private_state_mut(save)?,
                "publishedOpenGraphUnit",
                json!(value_to_key(&args[0])),
            )
        }
        "fast_forward" => {
            require_args(args, 1)?;
            fast_forward(save, map_index, arg_i64(args, 0)?.max(0))
        }
        "flash_debug" => {
            // The preservation server accepts this legacy sync override. Keep it for
            // protocol compatibility, although normal offline play never emits it.
            require_args(args, 7)?;
            let cash = arg_i64(args, 0)?;
            let xp = arg_i64(args, 2)?;
            let gold = arg_i64(args, 3)?;
            let oil = arg_i64(args, 4)?;
            let steel = arg_i64(args, 5)?;
            let wood = arg_i64(args, 6)?;
            {
                let player = save
                    .as_value_mut()
                    .get_mut("playerInfo")
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| "playerInfo must be an object".to_owned())?;
                player.insert("cash".to_owned(), json!(cash));
            }
            let map = map_mut(save, map_index)?
                .as_object_mut()
                .ok_or_else(|| "map must be an object".to_owned())?;
            map.insert("xp".to_owned(), json!(xp));
            map.insert("gold".to_owned(), json!(gold));
            map.insert("oil".to_owned(), json!(oil));
            map.insert("steel".to_owned(), json!(steel));
            map.insert("wood".to_owned(), json!(wood));
            Ok(())
        }
        _ => Err("command is not supported by the offline adapter".to_owned()),
    }
}

fn parse_resource_delta(values: Option<&Vec<Value>>) -> ResourceDelta {
    let value = |index: usize| {
        values
            .and_then(|items| items.get(index))
            .and_then(as_i64)
            .unwrap_or(0)
    };
    ResourceDelta {
        xp: value(1),
        gold: value(2),
        wood: value(3),
        oil: value(4),
        steel: value(5),
        cash: value(6),
        mana: value(7),
    }
}

fn place_catalog_item(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    map_index: usize,
    index: u64,
    item_id: i64,
    x: i64,
    y: i64,
    timestamp: i64,
    orientation: i64,
    owner: i64,
) -> Result<(), String> {
    require_catalog_item(catalog, item_id)?;
    let mut attributes = Map::new();
    if owner == 1 {
        let properties = catalog.item_properties(item_id);
        if properties.get("friend_assistable").and_then(as_i64).unwrap_or(0) > 0 {
            attributes.insert("si".to_owned(), json!([]));
        }
        if catalog
            .item(item_id)
            .and_then(|item| item.get("clicks_to_build"))
            .and_then(as_i64)
            .unwrap_or(0)
            > 0
        {
            attributes.insert("nc".to_owned(), json!(0));
        }
    }
    save.place_item_with_attributes(
        map_index,
        index,
        item_id,
        x,
        y,
        timestamp,
        orientation,
        owner,
        Value::Object(attributes),
    )?;
    if owner == 1 {
        bought_unit_add(save, item_id)?;
    }
    Ok(())
}

fn place_from_store(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    map_index: usize,
    index: u64,
    item_id: i64,
    x: i64,
    y: i64,
    timestamp: i64,
    orientation: i64,
    owner: i64,
) -> Result<(), String> {
    let count = get_store_count(save, map_index, item_id)?;
    if count <= 0 {
        return Err(format!("item {item_id} is not available in storage"));
    }
    place_catalog_item(
        save,
        catalog,
        map_index,
        index,
        item_id,
        x,
        y,
        timestamp,
        orientation,
        owner,
    )?;
    remove_store_item(save, map_index, item_id, 1)
}

fn require_catalog_item(catalog: &GameCatalog, item_id: i64) -> Result<(), String> {
    if catalog.contains_item(item_id) {
        Ok(())
    } else {
        Err(format!("item {item_id} is not in the preserved game catalogue"))
    }
}

fn require_existing_item(
    save: &LegacySave,
    catalog: &GameCatalog,
    map_index: usize,
    item_index: u64,
) -> Result<i64, String> {
    let item_id = get_map_item(save, map_index, item_index)?
        .as_array()
        .and_then(|tuple| tuple.first())
        .and_then(as_i64)
        .ok_or_else(|| format!("map item {item_index} has an invalid item ID"))?;
    require_catalog_item(catalog, item_id)?;
    Ok(item_id)
}

fn get_map_item(save: &LegacySave, map_index: usize, index: u64) -> Result<Value, String> {
    get_map_item_optional(save, map_index, index)
        .ok_or_else(|| format!("map item {index} was not found"))
}

fn get_map_item_optional(save: &LegacySave, map_index: usize, index: u64) -> Option<Value> {
    save.as_value()
        .get("maps")?
        .as_array()?
        .get(map_index)?
        .get("items")?
        .get(index.to_string())
        .cloned()
}

fn map_mut(save: &mut LegacySave, map_index: usize) -> Result<&mut Value, String> {
    save.as_value_mut()
        .get_mut("maps")
        .and_then(Value::as_array_mut)
        .and_then(|maps| maps.get_mut(map_index))
        .ok_or_else(|| format!("map {map_index} was not found"))
}

fn map_item_mut(
    save: &mut LegacySave,
    map_index: usize,
    item_index: u64,
) -> Result<&mut Value, String> {
    map_mut(save, map_index)?
        .get_mut("items")
        .and_then(Value::as_object_mut)
        .and_then(|items| items.get_mut(&item_index.to_string()))
        .ok_or_else(|| format!("map item {item_index} was not found"))
}

fn player_info_mut(save: &mut LegacySave) -> Result<&mut Map<String, Value>, String> {
    save.as_value_mut()
        .get_mut("playerInfo")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "save playerInfo must be an object".to_owned())
}

fn private_state_mut(save: &mut LegacySave) -> Result<&mut Map<String, Value>, String> {
    save.as_value_mut()
        .get_mut("privateState")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "save privateState must be an object".to_owned())
}

fn add_store_item(
    save: &mut LegacySave,
    map_index: usize,
    item_id: i64,
    quantity: i64,
) -> Result<(), String> {
    if quantity <= 0 {
        return Ok(());
    }
    let store = map_mut(save, map_index)?
        .get_mut("store")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "map store must be an object".to_owned())?;
    let key = item_id.to_string();
    let current = store.get(&key).and_then(as_i64).unwrap_or(0);
    store.insert(key, json!(current.saturating_add(quantity)));
    Ok(())
}

fn get_store_count(save: &LegacySave, map_index: usize, item_id: i64) -> Result<i64, String> {
    save.as_value()
        .get("maps")
        .and_then(Value::as_array)
        .and_then(|maps| maps.get(map_index))
        .and_then(|map| map.get("store"))
        .and_then(|store| store.get(item_id.to_string()))
        .and_then(as_i64)
        .ok_or_else(|| format!("stored item {item_id} was not found"))
}

fn remove_store_item(
    save: &mut LegacySave,
    map_index: usize,
    item_id: i64,
    quantity: i64,
) -> Result<(), String> {
    let store = map_mut(save, map_index)?
        .get_mut("store")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "map store must be an object".to_owned())?;
    let key = item_id.to_string();
    let current = store
        .get(&key)
        .and_then(as_i64)
        .ok_or_else(|| format!("stored item {item_id} was not found"))?;
    if quantity < 0 || current < quantity {
        return Err(format!("stored item {item_id} quantity is too low"));
    }
    if current == quantity {
        store.remove(&key);
    } else {
        store.insert(key, json!(current - quantity));
    }
    Ok(())
}

fn set_goal_progress(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    goal_index: usize,
    progress: Value,
) -> Result<(), String> {
    if goal_index >= catalog.goal_count() {
        return Err(format!(
            "goal index {goal_index} is outside the source catalogue ({} goals)",
            catalog.goal_count()
        ));
    }
    let goals = private_state_mut(save)?
        .get_mut("goals")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "privateState goals must be an array".to_owned())?;
    while goals.len() <= goal_index {
        goals.push(Value::Null);
    }
    goals[goal_index] = progress;
    Ok(())
}

fn change_inventory(
    save: &mut LegacySave,
    item_id: i64,
    quantity: i64,
    add: bool,
) -> Result<(), String> {
    let inventory = private_state_mut(save)?
        .get_mut("inventoryItems")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "privateState inventoryItems must be an object".to_owned())?;
    let key = item_id.to_string();
    let current = inventory.get(&key).and_then(as_i64).unwrap_or(0);
    if add {
        inventory.insert(key, json!(current.saturating_add(quantity)));
    } else if current <= quantity {
        inventory.remove(&key);
    } else {
        inventory.insert(key, json!(current - quantity));
    }
    Ok(())
}

fn bought_unit_add(save: &mut LegacySave, item_id: i64) -> Result<(), String> {
    let bought = private_state_mut(save)?
        .get_mut("boughtUnits")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "privateState boughtUnits must be an array".to_owned())?;
    let item_id = json!(item_id);
    if !bought.contains(&item_id) {
        bought.push(item_id);
    }
    Ok(())
}

fn append_unique(
    object: &mut Map<String, Value>,
    key: &str,
    value: Value,
) -> Result<(), String> {
    let list = object
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("privateState {key} must be an array"))?;
    if !list.contains(&value) {
        list.push(value);
    }
    Ok(())
}

fn record_dead_hero(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    item: &Value,
) -> Result<(), String> {
    let tuple = item
        .as_array()
        .ok_or_else(|| "map item must be an array".to_owned())?;
    let item_id = tuple
        .first()
        .and_then(as_i64)
        .ok_or_else(|| "map item has an invalid item ID".to_owned())?;
    let owner = tuple.get(7).and_then(as_i64).unwrap_or(0);
    let resurrectable = catalog
        .item_properties(item_id)
        .get("resurrectable")
        .and_then(as_i64)
        .unwrap_or(0);
    if owner != 1 || resurrectable <= 0 {
        return Ok(());
    }
    let dead = private_state_mut(save)?
        .get_mut("deadHeroes")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "privateState deadHeroes must be an object".to_owned())?;
    let key = item_id.to_string();
    let current = dead.get(&key).and_then(as_i64).unwrap_or(0);
    dead.insert(key, json!(current.saturating_add(1)));
    Ok(())
}

fn apply_battle_losses(
    save: &mut LegacySave,
    catalog: &GameCatalog,
    map_index: usize,
    units: &[Value],
) -> Result<(), String> {
    for unit in units {
        let tuple = unit
            .as_array()
            .ok_or_else(|| "battle unit row must be an array".to_owned())?;
        if tuple.len() < 4 {
            return Err("battle unit row must contain item ID, sent, before, and after counts".to_owned());
        }
        let item_id = as_i64(&tuple[0])
            .ok_or_else(|| "battle unit row contains an invalid item ID".to_owned())?;
        let before = as_i64(&tuple[2])
            .ok_or_else(|| "battle unit row contains an invalid pre-battle count".to_owned())?;
        let after = as_i64(&tuple[3])
            .ok_or_else(|| "battle unit row contains an invalid post-battle count".to_owned())?;
        let losses = before.saturating_sub(after).max(0) as usize;
        for _ in 0..losses {
            let found = save
                .as_value()
                .get("maps")
                .and_then(Value::as_array)
                .and_then(|maps| maps.get(map_index))
                .and_then(|map| map.get("items"))
                .and_then(Value::as_object)
                .and_then(|items| {
                    items.iter().find_map(|(index, item)| {
                        let values = item.as_array()?;
                        let same_item = values.first().and_then(as_i64) == Some(item_id);
                        let owner = values.get(7).and_then(as_i64).unwrap_or(0);
                        (same_item && owner != 0).then(|| index.parse::<u64>().ok()).flatten()
                    })
                });
            let Some(index) = found else { break };
            let removed = save.remove_item(map_index, index)?;
            record_dead_hero(save, catalog, &removed)?;
        }
    }
    Ok(())
}

fn update_training_queue(
    save: &mut LegacySave,
    map_index: usize,
    item_index: u64,
    timestamp: i64,
    unit_id: Option<i64>,
    add: bool,
) -> Result<(), String> {
    let tuple = map_item_mut(save, map_index, item_index)?
        .as_array_mut()
        .ok_or_else(|| "training building must be an array".to_owned())?;
    let attributes = tuple
        .get_mut(6)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "training building attributes must be an object".to_owned())?;
    let count = attributes.get("nu").and_then(as_i64).unwrap_or(0);
    if add {
        attributes.insert("nu".to_owned(), json!(count.saturating_add(1)));
        attributes.insert("ts".to_owned(), json!(timestamp));
        if let Some(id) = unit_id {
            attributes.insert("ui".to_owned(), json!(id));
        }
    } else if count > 1 {
        attributes.insert("nu".to_owned(), json!(count - 1));
        attributes.insert("ts".to_owned(), json!(timestamp));
    } else {
        attributes.remove("nu");
        attributes.remove("ts");
        attributes.remove("ui");
    }
    Ok(())
}

fn fast_forward(save: &mut LegacySave, map_index: usize, seconds: i64) -> Result<(), String> {
    let map = map_mut(save, map_index)?;
    let map_object = map
        .as_object_mut()
        .ok_or_else(|| "map must be an object".to_owned())?;
    for key in [
        "timestamp",
        "timestampLastChapter",
        "timestampLastTreasure",
        "timestampLastTrade",
    ] {
        subtract_timestamp(map_object, key, seconds);
    }
    if let Some(items) = map_object.get_mut("items").and_then(Value::as_object_mut) {
        for item in items.values_mut() {
            if let Some(tuple) = item.as_array_mut() {
                if let Some(value) = tuple.get_mut(3) {
                    *value = json!(as_i64(value).unwrap_or(0).saturating_sub(seconds).max(0));
                }
                if let Some(attributes) = tuple.get_mut(6).and_then(Value::as_object_mut) {
                    subtract_timestamp(attributes, "ts", seconds);
                }
            }
        }
    }
    if let Some(quest_times) = map_object.get_mut("questTimes").and_then(Value::as_object_mut) {
        for value in quest_times.values_mut() {
            *value = json!(as_i64(value).unwrap_or(0).saturating_sub(seconds).max(0));
        }
    }

    let private = private_state_mut(save)?;
    for key in [
        "timestampLastBonus",
        "timestampLastAllianceBonus",
        "timeStampDartsNewFree",
        "tsAttacksReset",
        "tsSpyingsReset",
    ] {
        subtract_timestamp(private, key, seconds);
    }
    if let Some(timers) = private.get_mut("timeStampDoResearch").and_then(Value::as_array_mut) {
        for value in timers {
            *value = json!(as_i64(value).unwrap_or(0).saturating_sub(seconds).max(0));
        }
    }
    Ok(())
}

fn subtract_timestamp(object: &mut Map<String, Value>, key: &str, seconds: i64) {
    if let Some(value) = object.get_mut(key) {
        *value = json!(as_i64(value).unwrap_or(0).saturating_sub(seconds).max(0));
    }
}

fn set_array_value(
    save: &mut LegacySave,
    key: &str,
    index: usize,
    value: Value,
) -> Result<(), String> {
    let values = private_state_mut(save)?
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("privateState {key} must be an array"))?;
    if index >= values.len() {
        return Err(format!("research type {index} is out of range"));
    }
    values[index] = value;
    Ok(())
}

fn increment_array_value(
    save: &mut LegacySave,
    key: &str,
    index: usize,
    increment: i64,
) -> Result<(), String> {
    let values = private_state_mut(save)?
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("privateState {key} must be an array"))?;
    let value = values
        .get_mut(index)
        .ok_or_else(|| format!("research type {index} is out of range"))?;
    let current = as_i64(value).unwrap_or(0);
    *value = json!(current.saturating_add(increment));
    Ok(())
}

fn parse_json_argument(value: &Value) -> Result<Value, String> {
    match value {
        Value::String(encoded) => serde_json::from_str(encoded)
            .map_err(|error| format!("invalid JSON command argument: {error}")),
        value => Ok(value.clone()),
    }
}

fn value_to_key(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

fn require_args(args: &[Value], count: usize) -> Result<(), String> {
    if args.len() < count {
        Err(format!("expected at least {count} arguments, got {}", args.len()))
    } else {
        Ok(())
    }
}

fn arg_i64(args: &[Value], index: usize) -> Result<i64, String> {
    args.get(index)
        .and_then(as_i64)
        .ok_or_else(|| format!("argument {index} must be an integer"))
}

fn arg_u64(args: &[Value], index: usize) -> Result<u64, String> {
    args.get(index)
        .and_then(Value::as_u64)
        .or_else(|| args.get(index).and_then(Value::as_str)?.parse().ok())
        .ok_or_else(|| format!("argument {index} must be a non-negative integer"))
}

fn arg_usize(args: &[Value], index: usize) -> Result<usize, String> {
    usize::try_from(arg_i64(args, index)?)
        .map_err(|_| format!("argument {index} cannot be negative"))
}

fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
}

fn as_usize(value: &Value) -> Option<usize> {
    value
        .as_u64()
        .and_then(|number| usize::try_from(number).ok())
        .or_else(|| value.as_str().and_then(|text| text.parse::<usize>().ok()))
}
