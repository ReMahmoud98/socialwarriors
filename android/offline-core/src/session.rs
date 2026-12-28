//! Owns a single running offline empire session and its loopback HTTP listener.
//!
//! Keep this value alive as long as Ruffle is displaying the SWF. Dropping it stops the local
//! listener; saves are already persisted after every successful command batch.

use crate::{GamePackage, LoopbackServer, SaveStore};
use std::path::Path;
use std::sync::Arc;

pub struct OfflineSession {
    profile_id: String,
    root_movie_url: String,
    server: LoopbackServer,
}

impl OfflineSession {
    /// Open the original game data, create a new local empire, and start the local API.
    pub fn create_new(
        repository_root: impl AsRef<Path>,
        save_root: impl AsRef<Path>,
        empire_name: Option<&str>,
        timestamp: i64,
    ) -> Result<Self, String> {
        let package = GamePackage::open(repository_root)?;
        let store = SaveStore::open(save_root)?;
        let (profile_id, api) =
            package.create_api_for_new_profile(store, empire_name, timestamp)?;
        Self::from_api(profile_id, api)
    }

    /// Resume the most recently used empire, or create the first local profile if none exist.
    /// The profile picker can use `SaveStore::list()` when multiple empires must be selectable.
    pub fn resume_latest_or_create(
        repository_root: impl AsRef<Path>,
        save_root: impl AsRef<Path>,
        default_empire_name: Option<&str>,
        timestamp: i64,
    ) -> Result<Self, String> {
        let package = GamePackage::open(repository_root)?;
        let store = SaveStore::open(save_root)?;
        if let Some(profile) = store.list()?.first() {
            let api = package.api_for_profile(store, &profile.player_id)?;
            return Self::from_api(profile.player_id.clone(), api);
        }
        let (profile_id, api) =
            package.create_api_for_new_profile(store, default_empire_name, timestamp)?;
        Self::from_api(profile_id, api)
    }

    /// Resume one selected local empire and start the local API for it.
    pub fn resume(
        repository_root: impl AsRef<Path>,
        save_root: impl AsRef<Path>,
        profile_id: &str,
    ) -> Result<Self, String> {
        let package = GamePackage::open(repository_root)?;
        let store = SaveStore::open(save_root)?;
        let api = package.api_for_profile(store, profile_id)?;
        Self::from_api(profile_id.to_owned(), api)
    }

    fn from_api(profile_id: String, api: crate::local_api::OfflineApi) -> Result<Self, String> {
        let server = LoopbackServer::start(Arc::new(api))?;
        let root_movie_url = server.bootstrap_url(&profile_id)?;
        Ok(Self {
            profile_id,
            root_movie_url,
            server,
        })
    }

    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }

    pub fn root_movie_url(&self) -> &str {
        &self.root_movie_url
    }

    pub fn local_api_base_url(&self) -> String {
        self.server.base_url()
    }

    pub fn local_api_address(&self) -> std::net::SocketAddr {
        self.server.address()
    }
}
