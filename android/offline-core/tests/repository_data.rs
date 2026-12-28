use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use social_wars_offline_core::assets::{AssetRequest, AssetRoot};
use social_wars_offline_core::protocol::{parse_flash_command_payload, DynamicEndpoint};
use social_wars_offline_core::{GameCatalog, GamePackage, SaveStore};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temporary_save_root() -> PathBuf {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "socialwars-offline-integration-{}-{id}",
        std::process::id()
    ))
}

#[test]
fn asset_router_decodes_paths_and_rejects_traversal() {
    let request =
        AssetRequest::parse("/static/socialwars/sprites/0001_house_1_m.swf?cache=123")
            .expect("a valid sprite request should parse");

    assert_eq!(request.root, AssetRoot::Game);
    assert_eq!(
        request.relative_path,
        PathBuf::from("sprites/0001_house_1_m.swf")
    );
    assert_eq!(request.content_type, "application/x-shockwave-flash");

    for path in [
        "/static/socialwars/%2e%2e/config/main.json",
        "/static/socialwars/sprites%2f..%2f..%2fconfig/main.json",
        "/static/socialwars/%5c..%5cconfig/main.json",
        "/static/socialwars/sprites/bad%GG.swf",
    ] {
        assert!(
            AssetRequest::parse(path).is_err(),
            "unsafe asset path was accepted: {path}"
        );
    }
}

#[test]
fn legacy_protocol_routes_and_command_payload_are_checked() {
    assert_eq!(
        DynamicEndpoint::from_path(
            "/dynamic/menvswomen/srvsexwars/get_game_config.php?language=en"
        ),
        Some(DynamicEndpoint::GetGameConfig)
    );
    assert_eq!(
        DynamicEndpoint::from_path("/dynamic/menvswomen/srvsexwars/command.php"),
        Some(DynamicEndpoint::Command)
    );
    assert_eq!(
        DynamicEndpoint::from_path("/dynamic/menvswomen/srvsexwars/not-a-route.php"),
        None
    );

    let payload = format!("{};{}", "a".repeat(64), r#"{"commands":[]}"#);
    let batch = parse_flash_command_payload(&payload)
        .expect("valid legacy command payload should parse");
    assert!(batch.commands.is_empty());

    assert!(parse_flash_command_payload(&format!("{};{{}}", "x".repeat(64))).is_err());
    assert!(parse_flash_command_payload("too-short").is_err());
}

#[test]
fn catalogue_applies_ordered_add_and_replace_operations() {
    let base = r#"{
        "items":[{"id":1,"name":"first"}],
        "goals":[],
        "levels":[{}],
        "label":"before"
    }"#;
    let patch = r#"[
        {"op":"add","path":"/items/-","value":{"id":2,"name":"second"}},
        {"op":"replace","path":"/label","value":"after"}
    ]"#;

    let catalogue = GameCatalog::from_json_with_patches(base, &[patch])
        .expect("supported JSON patch operations should apply");

    assert_eq!(catalogue.item_count(), 2);
    assert_eq!(catalogue.raw()["items"][1]["name"], "second");
    assert_eq!(catalogue.raw()["label"], "after");
}

#[test]
fn real_preserved_data_creates_a_local_empire_and_serves_the_game() {
    let root = repository_root();
    let package = GamePackage::open(&root)
        .expect("the checked-out preserved game data should form a valid package");

    assert_eq!(package.catalog().level_count(), 100);
    assert_eq!(package.catalog().goal_count(), 91);
    assert!(
        package.catalog().item_count() >= 900,
        "patched game catalogue unexpectedly lost items"
    );

    let save_root = temporary_save_root();
    let store = SaveStore::open(&save_root).expect("temporary save store should open");
    let timestamp = 1_800_000_000;
    let (profile_id, api) = package
        .create_api_for_new_profile(store, Some("CI Integration Empire"), timestamp)
        .expect("a fresh offline profile and all local villages should load");

    assert!(profile_id.starts_with("local-"));

    let health = api.dispatch("GET", "/health", &[], timestamp);
    assert_eq!(health.status, 200);
    let health_json: serde_json::Value =
        serde_json::from_slice(&health.body).expect("health response should be JSON");
    assert_eq!(health_json["mode"], "offline");

    let config_path = format!(
        "/dynamic/menvswomen/srvsexwars/get_game_config.php?user_key={}",
        api.session_key()
    );
    let config = api.dispatch("GET", &config_path, &[], timestamp);
    assert_eq!(config.status, 200, "game config request should succeed");
    let config_json: serde_json::Value =
        serde_json::from_slice(&config.body).expect("game config should be JSON");
    assert!(
        config_json["items"]
            .as_array()
            .is_some_and(|items| items.len() >= 900)
    );

    let player_body = format!("USERID={profile_id}&user_key={}", api.session_key());
    let player = api.dispatch(
        "POST",
        "/dynamic/menvswomen/srvsexwars/get_player_info.php",
        player_body.as_bytes(),
        timestamp,
    );
    assert_eq!(player.status, 200, "fresh local profile should be returned");
    let player_json: serde_json::Value =
        serde_json::from_slice(&player.body).expect("player info should be JSON");
    assert_eq!(player_json["playerInfo"]["name"], "CI Integration Empire");

    let sprite = api.dispatch(
        "GET",
        "/static/socialwars/sprites/0001_house_1_m.swf",
        &[],
        timestamp,
    );
    assert_eq!(sprite.status, 200, "known building sprite should be served");
    assert!(
        sprite.body.len() > 8,
        "building sprite response should contain a SWF payload"
    );
    assert_eq!(sprite.content_type, "application/x-shockwave-flash");

    drop(api);
    fs::remove_dir_all(&save_root).expect("temporary save store should be removable");
}
