//! Loads a complete offline Social Wars data package and creates local game sessions.
//!
//! The input directory is the root of the preserved repository checkout, containing
//! `assets/`, `config/`, `templates/`, and `villages/`.

use crate::catalog::GameCatalog;
use crate::local_api::OfflineApi;
use crate::offline_game::OfflineGame;
use crate::{LegacySave, SaveStore};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct GamePackage {
    repository_root: PathBuf,
    catalog: GameCatalog,
    initial_village: String,
}

impl GamePackage {
    /// Open and validate the preserved data directories. Patches are applied in the
    /// exact order declared by `config/patch/patches.txt`.
    pub fn open(repository_root: impl AsRef<Path>) -> Result<Self, String> {
        let repository_root = repository_root
            .as_ref()
            .canonicalize()
            .map_err(|error| format!("Could not resolve Social Wars data folder: {error}"))?;

        let config_root = repository_root.join("config");
        let patch_root = config_root.join("patch");
        let base_config = read_required(&config_root.join("main.json"))?;
        let patch_list = read_required(&patch_root.join("patches.txt"))?;
        let initial_village = read_required(&repository_root.join("villages/initial.json"))?;

        let mut patches = Vec::new();
        for line in patch_list.lines() {
            let entry = line.trim();
            if entry.is_empty() || entry.starts_with('#') {
                continue;
            }
            let file_name = if entry.ends_with(".json") {
                entry.to_owned()
            } else {
                format!("{entry}.json")
            };
            if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
                return Err(format!("Invalid game-config patch name: {entry}"));
            }
            patches.push(read_required(&patch_root.join(file_name))?);
        }

        let patch_refs = patches.iter().map(String::as_str).collect::<Vec<_>>();
        let catalog = GameCatalog::from_json_with_patches(&base_config, &patch_refs)?;

        for required in [
            "assets/sprites",
            "assets/thumbs",
            "assets/images",
            "assets/sounds",
            "assets/fonts",
            "assets/characters_2",
            "assets/fx",
            "assets/magic",
            "assets/swf",
            "templates",
            "villages/quest",
        ] {
            let path = repository_root.join(required);
            if !path.is_dir() {
                return Err(format!("Offline game package is missing {required}/"));
            }
        }
        for required in [
            "assets/flash/SWLoader.swf",
            "assets/flash/Basesec_1.5.4.swf",
        ] {
            let path = repository_root.join(required);
            if !path.is_file() {
                return Err(format!("Offline game package is missing {required}"));
            }
        }

        Ok(Self {
            repository_root,
            catalog,
            initial_village,
        })
    }

    pub fn catalog(&self) -> &GameCatalog {
        &self.catalog
    }

    pub fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    pub fn game_assets_root(&self) -> PathBuf {
        self.repository_root.join("assets")
    }

    pub fn template_assets_root(&self) -> PathBuf {
        self.repository_root.join("templates")
    }

    /// Create a fresh empire and immediately persist it in the supplied local store.
    pub fn create_profile(
        &self,
        store: &SaveStore,
        empire_name: Option<&str>,
        timestamp: i64,
    ) -> Result<LegacySave, String> {
        store.create_new(&self.initial_village, timestamp, empire_name)
    }

    /// Build the complete offline API for an existing profile. Static villages are
    /// loaded as local computer opponents, and quest villages are loaded from disk.
    pub fn api_for_profile(
        &self,
        store: SaveStore,
        profile_id: &str,
    ) -> Result<OfflineApi, String> {
        let save = store.load(profile_id)?;
        let game = OfflineGame::new(save, self.catalog.clone());
        let mut api = OfflineApi::new(
            game,
            store,
            self.game_assets_root(),
            self.template_assets_root(),
        )?;
        self.register_local_villages(&mut api)?;
        Ok(api)
    }

    /// Create a new profile and construct its offline API in one operation.
    pub fn create_api_for_new_profile(
        &self,
        store: SaveStore,
        empire_name: Option<&str>,
        timestamp: i64,
    ) -> Result<(String, OfflineApi), String> {
        let save = self.create_profile(&store, empire_name, timestamp)?;
        let profile_id = save
            .player_id()
            .ok_or_else(|| "New local save did not receive a profile ID".to_owned())?
            .to_owned();
        let api = self.api_for_profile(store, &profile_id)?;
        Ok((profile_id, api))
    }

    fn register_local_villages(&self, api: &mut OfflineApi) -> Result<(), String> {
        let villages_root = self.repository_root.join("villages");
        for entry in fs::read_dir(&villages_root)
            .map_err(|error| format!("Could not read local village data: {error}"))?
        {
            let entry = entry.map_err(|error| format!("Could not read village entry: {error}"))?;
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            if path.file_name().and_then(|value| value.to_str()) == Some("initial.json") {
                continue;
            }
            let source = read_required(&path)?;
            let village = LegacySave::from_json(&source)?;
            let player_id = village
                .player_id()
                .ok_or_else(|| format!("Village {} is missing its player ID", path.display()))?
                .to_owned();
            api.register_local_neighbor(&player_id, &source)?;
        }

        let quest_root = villages_root.join("quest");
        for entry in fs::read_dir(&quest_root)
            .map_err(|error| format!("Could not read local quest data: {error}"))?
        {
            let entry = entry.map_err(|error| format!("Could not read quest entry: {error}"))?;
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let source = read_required(&path)?;
            let village = LegacySave::from_json(&source)?;
            let player_id = village
                .player_id()
                .ok_or_else(|| format!("Quest {} is missing its player ID", path.display()))?
                .to_owned();
            api.register_static_village(&player_id, &source)?;
        }
        Ok(())
    }
}

fn read_required(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))
}
