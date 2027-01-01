//! Stable C ABI for the future Android/JNI host.
//! The bridge exposes plain C-compatible values and does not own caller memory.

use crate::assets::AssetManifest;
use crate::atlas::pack_manifest_json;
use crate::render::Camera;
use crate::timeline::TimelineManifest;
use crate::session::NativeSession;
use crate::session::SessionError;
use crate::save::MAX_SAVE_BYTES;
use crate::{GridPoint, ResourceBundle};
use crate::ENGINE_PROTOCOL_VERSION;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NativeCamera {
    pub center_x: f32,
    pub center_y: f32,
    pub zoom: f32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub tile_width: f32,
    pub tile_height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NativeScreenPoint { pub x: f32, pub y: f32 }

#[no_mangle]
pub extern "C" fn sw_native_engine_protocol_version() -> u32 {
    ENGINE_PROTOCOL_VERSION
}

/// Projects one world coordinate into screen pixels.
/// Returns 0 on success, -1 for null pointers, and -2 for invalid input.
///
/// # Safety
/// The pointers must refer to valid structures for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn sw_native_camera_project(
    camera: *const NativeCamera, world_x: f32, world_y: f32,
    output: *mut NativeScreenPoint,
) -> i32 {
    if camera.is_null() || output.is_null() { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let source = unsafe { *camera };
    let camera = Camera {
        center_x: source.center_x, center_y: source.center_y, zoom: source.zoom,
        viewport_width: source.viewport_width, viewport_height: source.viewport_height,
        tile_width: source.tile_width, tile_height: source.tile_height,
    };
    match camera.project(world_x, world_y) {
        Ok(point) => {
            // SAFETY: output validity is part of the C ABI contract.
            unsafe { *output = NativeScreenPoint { x: point.x, y: point.y }; }
            0
        }
        Err(_) => -2,
    }
}



/// Validates a serialized bitmap manifest before Android opens any referenced assets.
///
/// Returns 0 when valid, -1 for invalid pointer/length, -2 for invalid JSON,
/// and -3 for schema or provenance validation errors.
///
/// # Safety
/// `manifest` must point to `manifest_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_asset_manifest_validate(
    manifest: *const u8,
    manifest_len: usize,
) -> i32 {
    if manifest.is_null() || manifest_len == 0 || manifest_len > 32 * 1024 * 1024 {
        return -1;
    }
    // SAFETY: input validity is part of this function's documented C ABI contract.
    let input = unsafe { std::slice::from_raw_parts(manifest, manifest_len) };
    match AssetManifest::from_json(input) {
        Ok(_) => 0,
        Err(crate::assets::AssetManifestError::InvalidJson) => -2,
        Err(_) => -3,
    }
}

/// Validates a serialized root/sprite animation timeline manifest.
///
/// Returns 0 when valid, -1 for invalid pointer/length, -2 for invalid JSON,
/// and -3 for schema, frame, or event validation errors.
///
/// # Safety
/// `manifest` must point to `manifest_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_timeline_manifest_validate(
    manifest: *const u8,
    manifest_len: usize,
) -> i32 {
    if manifest.is_null() || manifest_len == 0 || manifest_len > 32 * 1024 * 1024 {
        return -1;
    }
    // SAFETY: input validity is part of this function's documented C ABI contract.
    let input = unsafe { std::slice::from_raw_parts(manifest, manifest_len) };
    match TimelineManifest::from_json(input) {
        Ok(_) => 0,
        Err(crate::timeline::TimelineManifestError::InvalidJson) => -2,
        Err(_) => -3,
    }
}

/// Builds a JSON atlas layout from a validated bitmap manifest.
///
/// Returns the required/output byte count on success (including when the output buffer is
/// absent or too small), -1 for invalid pointers/length, -2 for an invalid manifest, and
/// -3 for atlas layout or serialization errors.
///
/// # Safety
/// `manifest` must point to `manifest_len` readable bytes. If `output_capacity` is nonzero,
/// `output` must point to that many writable bytes. A null output with zero capacity is a
/// supported size-query operation.
#[no_mangle]
pub unsafe extern "C" fn sw_native_atlas_layout_json(
    manifest: *const u8,
    manifest_len: usize,
    max_texture_size: u32,
    padding: u32,
    output: *mut u8,
    output_capacity: usize,
) -> isize {
    if manifest.is_null() || manifest_len == 0 || manifest_len > 32 * 1024 * 1024
        || (output.is_null() && output_capacity != 0)
    {
        return -1;
    }
    // SAFETY: input validity is part of this function's documented C ABI contract.
    let input = unsafe { std::slice::from_raw_parts(manifest, manifest_len) };
    let encoded = match pack_manifest_json(input, max_texture_size, padding) {
        Ok(value) => value,
        Err(crate::atlas::AtlasError::InvalidManifest) => return -2,
        Err(_) => return -3,
    };
    let required = encoded.len();
    if output.is_null() || output_capacity < required {
        return isize::try_from(required).unwrap_or(-3);
    }
    // SAFETY: output capacity is checked and pointer validity is part of the C ABI contract.
    unsafe { std::ptr::copy_nonoverlapping(encoded.as_ptr(), output, required) };
    isize::try_from(required).unwrap_or(-3)
}



/// Opaque, stateful gameplay session handle.
pub struct SWNativeSession {
    inner: NativeSession,
}

fn session_error_code(error: SessionError) -> i32 {
    match error {
        SessionError::Engine(crate::EngineError::OutOfBounds) => -2,
        SessionError::Engine(crate::EngineError::Occupied) => -3,
        SessionError::Engine(crate::EngineError::InsufficientResources) => -4,
        SessionError::Engine(crate::EngineError::UnitMissing) => -5,
        SessionError::Engine(crate::EngineError::TargetMissing) => -6,
        SessionError::Engine(crate::EngineError::PathNotFound) => -7,
        SessionError::Engine(crate::EngineError::PathSearchLimit) => -8,
        SessionError::BuildingDefinitionMissing => -9,
        SessionError::UnitDefinitionMissing => -10,
        SessionError::Engine(crate::EngineError::BuildingMissing) => -12,
        SessionError::Engine(crate::EngineError::NothingToCollect) => -13,
        SessionError::Engine(crate::EngineError::CollectionLimitReached) => -14,
        SessionError::Engine(crate::EngineError::ResourceOverflow) => -15,
        SessionError::Engine(crate::EngineError::BuildingDefinitionMismatch) => -16,
        SessionError::Engine(crate::EngineError::CollectionCountOverflow) => -17,
        SessionError::Engine(crate::EngineError::CollectionCoolingDown { .. }) => -18,
        SessionError::Engine(crate::EngineError::InvalidTimestamp) => -19,
        SessionError::Engine(crate::EngineError::ExperienceOverflow) => -20,
        SessionError::Engine(crate::EngineError::TimeOverflow) => -25,
        SessionError::Engine(crate::EngineError::BuildingUnderConstruction { .. }) => -24,
        SessionError::BuildingLevelLocked { .. } | SessionError::UnitLevelLocked { .. } => -22,
        SessionError::TrainingFacilityMissing(_) => -23,
        SessionError::Engine(crate::EngineError::WorkerNotEligible) => -26,
        SessionError::Engine(crate::EngineError::WorkerAlreadyAssigned) => -27,
        SessionError::Engine(crate::EngineError::ProductionBuildingIneligible) => -28,
        SessionError::Engine(crate::EngineError::ProductionCapacityReached) => -29,
        SessionError::Engine(crate::EngineError::ProductionOptionMissing) => -30,
        SessionError::Engine(crate::EngineError::ProductionTimeOverflow) => -31,
        SessionError::Engine(crate::EngineError::ProductionYieldInvalid) => -32,
        SessionError::Engine(crate::EngineError::ProductionNotReady { .. }) => -33,
        SessionError::Engine(crate::EngineError::InvalidInventoryItem) => -34,
        SessionError::Engine(crate::EngineError::InventoryAmountOverflow) => -35,
        SessionError::Engine(crate::EngineError::InventoryItemMissing) => -36,
        SessionError::Engine(crate::EngineError::InsufficientInventoryItems) => -37,
        SessionError::Engine(crate::EngineError::UpgradeUnavailable) => -38,
        SessionError::Engine(crate::EngineError::UpgradeCollision) => -39,
        SessionError::Engine(crate::EngineError::BuildingNotPurchasable) => -40,
        SessionError::Engine(crate::EngineError::BuildingNotOwned) => -41,
        SessionError::Engine(crate::EngineError::InvalidOwner) => -42,
        SessionError::Save(crate::save::SaveError::PayloadTooLarge { .. }) => -43,
        SessionError::Engine(crate::EngineError::UnitNotOwned) => -44,
        SessionError::Engine(crate::EngineError::FriendlyTarget) => -45,
        SessionError::Engine(crate::EngineError::PopulationLimitReached) => -46,
        SessionError::Engine(crate::EngineError::StorageLimitReached { .. }) => -47,
        SessionError::Engine(crate::EngineError::InvalidCommand) => -48,
        SessionError::ResearchUnavailable
        | SessionError::ResearchActive
        | SessionError::ResearchAlreadyCompleted => -49,
        SessionError::CampaignLocked
        | SessionError::CampaignActive
        | SessionError::CampaignNotActive => -50,
        SessionError::GoalMissing | SessionError::GoalAlreadyClaimed => -51,
        SessionError::GoalNotCompleted => -54,
        SessionError::TrainingQueueFull | SessionError::TrainingQueueItemMissing => -52,
        SessionError::LegacyImport(_) => -53,
        _ => -11,
    }
}

fn write_ffi_bytes(data: &[u8], output: *mut u8, output_capacity: usize) -> isize {
    if data.is_empty() || data.len() > MAX_SAVE_BYTES
        || (output.is_null() && output_capacity != 0)
    {
        return -1;
    }
    let required = match isize::try_from(data.len()) {
        Ok(value) => value,
        Err(_) => return -1,
    };
    if output.is_null() || output_capacity < data.len() {
        return required;
    }
    // SAFETY: caller promises output_capacity writable bytes; required size is checked above.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), output, data.len()) };
    required
}

/// Create a world using the embedded Social Wars 1.5.4 catalogue and ordered patches.
/// Returns null when input resources, dimensions, catalogue loading, or allocation fails.
#[no_mangle]
pub extern "C" fn sw_native_session_create(
    width: u32,
    height: u32,
    gold: i64,
    cash: i64,
    wood: i64,
    oil: i64,
    steel: i64,
) -> *mut SWNativeSession {
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32
        || [gold, cash, wood, oil, steel].iter().any(|value| *value < 0)
    {
        return std::ptr::null_mut();
    }
    let resources = ResourceBundle { gold, cash, wood, oil, steel };
    match NativeSession::new(width as u16, height as u16, resources) {
        Ok(inner) => Box::into_raw(Box::new(SWNativeSession { inner })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Restore a native session from a versioned save payload.
///
/// # Safety
/// save_json must point to save_len readable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_load(
    save_json: *const u8,
    save_len: usize,
) -> *mut SWNativeSession {
    if save_json.is_null() || save_len == 0 || save_len > MAX_SAVE_BYTES {
        return std::ptr::null_mut();
    }
    // SAFETY: input validity is part of this function's C ABI contract.
    let input = unsafe { std::slice::from_raw_parts(save_json, save_len) };
    let Ok(json) = std::str::from_utf8(input) else { return std::ptr::null_mut() };
    match NativeSession::from_save(json) {
        Ok(inner) => Box::into_raw(Box::new(SWNativeSession { inner })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Restore a native session from an original Flash/offline-core JSON village save.
///
/// # Safety
/// save_json must point to save_len readable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_load_legacy(
    save_json: *const u8,
    save_len: usize,
) -> *mut SWNativeSession {
    if save_json.is_null() || save_len == 0 || save_len > MAX_SAVE_BYTES {
        return std::ptr::null_mut();
    }
    let input = unsafe { std::slice::from_raw_parts(save_json, save_len) };
    let Ok(json) = std::str::from_utf8(input) else { return std::ptr::null_mut() };
    match NativeSession::import_legacy_save(json) {
        Ok((inner, _report)) => Box::into_raw(Box::new(SWNativeSession { inner })),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Destroy a session handle created by create or load.
///
/// # Safety
/// session must be null or a live handle returned by a session create/load function.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_destroy(session: *mut SWNativeSession) {
    if !session.is_null() {
        // SAFETY: ownership was transferred to the caller by Box::into_raw.
        drop(unsafe { Box::from_raw(session) });
    }
}

/// Seed a prebuilt catalogue building without player XP or a construction timer.
///
/// # Safety
/// session and output_instance_id must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_place_building(
    session: *mut SWNativeSession,
    definition_id: i64,
    x: i32,
    y: i32,
    rotation_quadrants: u8,
    output_instance_id: *mut u64,
) -> i32 {
    if session.is_null() || output_instance_id.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.seed_building(
        definition_id, GridPoint { x, y }, rotation_quadrants,
    ) {
        Ok(id) => {
            // SAFETY: output pointer validity is part of this function's C ABI contract.
            unsafe { *output_instance_id = id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Place a catalogue building and record the placement timestamp for its first activation.
///
/// # Safety
/// session and output_instance_id must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_place_building_at(
    session: *mut SWNativeSession,
    definition_id: i64,
    x: i32,
    y: i32,
    rotation_quadrants: u8,
    placed_at_unix_seconds: u64,
    output_instance_id: *mut u64,
) -> i32 {
    if session.is_null() || output_instance_id.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.place_building_at(
        definition_id, GridPoint { x, y }, rotation_quadrants, placed_at_unix_seconds,
    ) {
        Ok(id) => {
            unsafe { *output_instance_id = id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Relocate an existing building without resetting its state or construction timers.
///
/// # Safety
/// session must be a live session handle.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_move_building(
    session: *mut SWNativeSession,
    instance_id: u64,
    x: i32,
    y: i32,
) -> i32 {
    if session.is_null() || instance_id == 0 { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.move_building(instance_id, GridPoint { x, y })
        .map_or_else(session_error_code, |_| 0)
}

/// Seed a pre-existing catalogue unit without player training XP; writes its instance ID.
///
/// # Safety
/// session and output_instance_id must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_spawn_unit(
    session: *mut SWNativeSession,
    definition_id: i64,
    x: i32,
    y: i32,
    owner: u8,
    output_instance_id: *mut u64,
) -> i32 {
    if session.is_null() || output_instance_id.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.seed_unit(definition_id, GridPoint { x, y }, owner) {
        Ok(id) => {
            // SAFETY: output pointer validity is part of this function's C ABI contract.
            unsafe { *output_instance_id = id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Train a unit through the player-facing path, enforcing source level and facility rules.
///
/// # Safety
/// session and output_instance_id must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_train_unit(
    session: *mut SWNativeSession,
    definition_id: i64,
    x: i32,
    y: i32,
    owner: u8,
    now_unix_seconds: u64,
    output_instance_id: *mut u64,
) -> i32 {
    if session.is_null() || output_instance_id.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.train_unit(
        definition_id, GridPoint { x, y }, owner, now_unix_seconds,
    ) {
        Ok(id) => {
            // SAFETY: output pointer validity is part of this function's C ABI contract.
            unsafe { *output_instance_id = id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Assign an eligible owned worker to a completed resource depot.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_assign_worker(
    session: *mut SWNativeSession,
    worker_id: u64,
    building_id: u64,
    owner: u8,
    option_index: u32,
    now_unix_seconds: u64,
) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.assign_worker(
        worker_id, building_id, owner, option_index as usize, now_unix_seconds,
    ).map_or_else(session_error_code, |_| 0)
}

/// Claim a completed worker shift. Writes the reward and remaining time on a -33 response.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_claim_worker_production(
    session: *mut SWNativeSession,
    worker_id: u64,
    now_unix_seconds: u64,
    output_amount: *mut i64,
    output_resource_code: *mut u8,
    output_building_id: *mut u64,
    output_remaining_seconds: *mut u64,
) -> i32 {
    if session.is_null() || output_amount.is_null() || output_resource_code.is_null()
        || output_building_id.is_null() || output_remaining_seconds.is_null()
    {
        return -1;
    }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.claim_worker_production(worker_id, now_unix_seconds) {
        Ok(result) => {
            unsafe {
                *output_amount = result.amount;
                *output_resource_code = result.resource.ffi_code();
                *output_building_id = result.building_instance_id;
                *output_remaining_seconds = 0;
            }
            0
        }
        Err(SessionError::Engine(crate::EngineError::ProductionNotReady { remaining_seconds })) => {
            unsafe { *output_remaining_seconds = remaining_seconds; }
            -33
        }
        Err(error) => session_error_code(error),
    }
}

/// Add a source inventory item from a trusted reward/quest transaction.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_add_inventory_item(
    session: *mut SWNativeSession,
    item_id: i64,
    quantity: u32,
) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.add_inventory_item(item_id, quantity)
        .map_or_else(session_error_code, |_| 0)
}

/// Consume owned inventory from a trusted in-game transaction.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_remove_inventory_item(
    session: *mut SWNativeSession,
    item_id: i64,
    quantity: u32,
) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.remove_inventory_item(item_id, quantity)
        .map_or_else(session_error_code, |_| 0)
}

/// Upgrade one placed building to its linked source-catalogue definition.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_upgrade_building(
    session: *mut SWNativeSession,
    instance_id: u64,
    now_unix_seconds: u64,
    output_definition_id: *mut i64,
) -> i32 {
    if session.is_null() || output_definition_id.is_null() { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.upgrade_building_at(instance_id, now_unix_seconds) {
        Ok(definition_id) => {
            unsafe { *output_definition_id = definition_id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Order a unit to move to a world-grid destination.
///
/// # Safety
/// session must be a live session handle.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_order_move(
    session: *mut SWNativeSession,
    unit_id: u64,
    x: i32,
    y: i32,
) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.order_unit_move(unit_id, GridPoint { x, y })
        .map_or_else(session_error_code, |_| 0)
}

/// Order a unit to attack a building instance.
///
/// # Safety
/// session must be a live session handle.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_order_attack(
    session: *mut SWNativeSession,
    unit_id: u64,
    target_building_id: u64,
) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.order_unit_attack(unit_id, target_building_id)
        .map_or_else(session_error_code, |_| 0)
}

/// Collect the catalogue-defined resource reward from a placed building.
///
/// On success, writes the amount, resource code (1 gold, 2 cash, 3 wood, 4 oil,
/// 5 steel), XP, and cooldown seconds on a -18 response.
///
/// # Safety
/// session and all five output pointers must be valid.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_collect_building(
    session: *mut SWNativeSession,
    building_id: u64,
    now_unix_seconds: u64,
    output_amount: *mut i64,
    output_resource_code: *mut u8,
    output_remaining: *mut i64,
    output_experience: *mut u64,
    output_cooldown_remaining: *mut u64,
) -> i32 {
    if session.is_null() || output_amount.is_null() || output_resource_code.is_null()
        || output_remaining.is_null() || output_experience.is_null()
        || output_cooldown_remaining.is_null()
    {
        return -1;
    }
    // SAFETY: pointer validity is part of this function's documented C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.collect_building(building_id, now_unix_seconds) {
        Ok(result) => {
            unsafe {
                *output_amount = result.amount;
                *output_resource_code = result.resource.ffi_code();
                *output_remaining = result.remaining.map(i64::from).unwrap_or(-1);
                *output_experience = result.experience;
                *output_cooldown_remaining = 0;
            }
            0
        }
        Err(SessionError::Engine(crate::EngineError::CollectionCoolingDown { remaining_seconds })) => {
            unsafe { *output_cooldown_remaining = remaining_seconds; }
            -18
        }
        Err(SessionError::Engine(crate::EngineError::BuildingUnderConstruction { remaining_seconds })) => {
            unsafe { *output_cooldown_remaining = remaining_seconds; }
            -24
        }
        Err(error) => session_error_code(error),
    }
}

/// Advance one deterministic simulation tick.
///
/// # Safety
/// session must be a live session handle.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_advance_tick(session: *mut SWNativeSession) -> i32 {
    if session.is_null() { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    session.inner.advance_tick().map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_collect_all_ready(
    session: *mut SWNativeSession,
    now_unix_seconds: u64,
    output_count: *mut u32,
) -> i32 {
    if session.is_null() || output_count.is_null() { return -1; }
    let session = unsafe { &mut *session };
    match session.inner.collect_all_ready(now_unix_seconds) {
        Ok((count, _bundle)) => {
            unsafe { *output_count = count; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_buy_inventory_item(
    session: *mut SWNativeSession,
    item_id: i64,
    quantity: u32,
) -> i32 {
    if session.is_null() { return -1; }
    let session = unsafe { &mut *session };
    session.inner.buy_inventory_item(item_id, quantity)
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_enqueue_training(
    session: *mut SWNativeSession,
    definition_id: i64,
    x: i32,
    y: i32,
    owner: u8,
    now_unix_seconds: u64,
    output_queue_id: *mut u64,
) -> i32 {
    if session.is_null() || output_queue_id.is_null() { return -1; }
    let session = unsafe { &mut *session };
    match session.inner.enqueue_unit_training(
        definition_id, GridPoint { x, y }, owner, now_unix_seconds,
    ) {
        Ok(queue_id) => {
            unsafe { *output_queue_id = queue_id; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_cancel_training(
    session: *mut SWNativeSession,
    queue_id: u64,
) -> i32 {
    if session.is_null() || queue_id == 0 { return -1; }
    let session = unsafe { &mut *session };
    session.inner.cancel_training_queue_item(queue_id)
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_order_attack_unit(
    session: *mut SWNativeSession,
    unit_id: u64,
    target_unit_id: u64,
) -> i32 {
    if session.is_null() { return -1; }
    let session = unsafe { &mut *session };
    session.inner.order_unit_attack_unit(unit_id, target_unit_id)
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_start_research(
    session: *mut SWNativeSession,
    tech_id: *const u8,
    tech_id_len: usize,
    now_unix_seconds: u64,
) -> i32 {
    if session.is_null() || tech_id.is_null() || tech_id_len == 0 || tech_id_len > 256 {
        return -1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(tech_id, tech_id_len) };
    let Ok(tech_str) = std::str::from_utf8(bytes) else { return -1 };
    let session = unsafe { &mut *session };
    session.inner.start_research(tech_str, now_unix_seconds)
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_cancel_research(
    session: *mut SWNativeSession,
) -> i32 {
    if session.is_null() { return -1; }
    let session = unsafe { &mut *session };
    session.inner.cancel_research()
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_start_campaign(
    session: *mut SWNativeSession,
    stage_id: u32,
    now_unix_seconds: u64,
) -> i32 {
    if session.is_null() { return -1; }
    let session = unsafe { &mut *session };
    session.inner.start_campaign(stage_id, now_unix_seconds)
        .map_or_else(session_error_code, |_| 0)
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_finish_campaign(
    session: *mut SWNativeSession,
    now_unix_seconds: u64,
    output_reward_granted: *mut u8,
) -> i32 {
    if session.is_null() || output_reward_granted.is_null() { return -1; }
    let session = unsafe { &mut *session };
    match session.inner.finish_campaign(now_unix_seconds) {
        Ok(granted) => {
            unsafe { *output_reward_granted = u8::from(granted); }
            0
        }
        Err(error) => session_error_code(error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_claim_goal(
    session: *mut SWNativeSession,
    goal_id: i64,
    output_reward: *mut i64,
) -> i32 {
    if session.is_null() || output_reward.is_null() { return -1; }
    let session = unsafe { &mut *session };
    match session.inner.claim_goal(goal_id) {
        Ok(reward) => {
            unsafe { *output_reward = reward; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_world_checksum(
    session: *const SWNativeSession,
) -> u64 {
    if session.is_null() { return 0; }
    let session = unsafe { &*session };
    session.inner.world_checksum()
}

#[no_mangle]
pub unsafe extern "C" fn sw_native_session_apply_command_json(
    session: *mut SWNativeSession,
    command_json: *const u8,
    command_len: usize,
    output_checksum_after: *mut u64,
) -> i32 {
    if session.is_null() || command_json.is_null() || command_len == 0
        || command_len > 64 * 1024 || output_checksum_after.is_null()
    {
        return -1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(command_json, command_len) };
    let Ok(json_str) = std::str::from_utf8(bytes) else { return -1 };
    let session = unsafe { &mut *session };
    match session.inner.apply_verified_command_json(json_str) {
        Ok(receipt) => {
            unsafe { *output_checksum_after = receipt.checksum_after; }
            0
        }
        Err(error) => session_error_code(error),
    }
}

/// Return the source catalogue used to build Android's build and training palettes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_catalog_json(
    session: *const SWNativeSession,
    output: *mut u8,
    output_capacity: usize,
) -> isize {
    if session.is_null() || (output.is_null() && output_capacity != 0) { return -1; }
    // SAFETY: pointer validity is part of the C ABI contract.
    let session = unsafe { &*session };
    match session.inner.catalog_json() {
        Ok(json) => write_ffi_bytes(&json, output, output_capacity),
        Err(_) => -2,
    }
}

/// Serialize the current versioned world save. Null output with capacity zero queries size.
///
/// # Safety
/// session must be live. Non-null output must provide output_capacity writable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_save_json(
    session: *const SWNativeSession,
    output: *mut u8,
    output_capacity: usize,
) -> isize {
    if session.is_null() || (output.is_null() && output_capacity != 0) { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &*session };
    match session.inner.save_json() {
        Ok(json) => write_ffi_bytes(json.as_bytes(), output, output_capacity),
        Err(error) => session_error_code(error) as isize,
    }
}

/// Return the scene/resource snapshot for the Android renderer and HUD.
///
/// # Safety
/// session must be live. Non-null output must provide output_capacity writable bytes.
#[no_mangle]
pub unsafe extern "C" fn sw_native_session_snapshot_json(
    session: *mut SWNativeSession,
    output: *mut u8,
    output_capacity: usize,
) -> isize {
    if session.is_null() || (output.is_null() && output_capacity != 0) { return -1; }
    // SAFETY: pointer validity is part of this function's C ABI contract.
    let session = unsafe { &mut *session };
    match session.inner.snapshot_json() {
        Ok(json) => write_ffi_bytes(&json, output, output_capacity),
        Err(_) => -2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample_camera() -> NativeCamera {
        NativeCamera { center_x: 0.0, center_y: 0.0, zoom: 1.0, viewport_width: 800, viewport_height: 600, tile_width: 64.0, tile_height: 32.0 }
    }
    #[test]
    fn exports_version_and_projects_coordinates() {
        assert_eq!(sw_native_engine_protocol_version(), ENGINE_PROTOCOL_VERSION);
        let source = sample_camera();
        let mut output = NativeScreenPoint::default();
        let status = unsafe { sw_native_camera_project(&source, 1.0, 0.0, &mut output) };
        assert_eq!(status, 0);
        assert_eq!(output, NativeScreenPoint { x: 432.0, y: 316.0 });
    }

    #[test]
    fn exports_atlas_layout_json_with_size_query() {
        let manifest = br#"{
            "schema_version":1,
            "source":"test.swf",
            "source_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "bitmap_count":1,
            "bitmaps":[{
                "character_id":9,"format":"png","path":"sprite.png",
                "width":16,"height":16,"alpha":false,
                "source":"test.swf",
                "source_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }]
        }"#;
        let required = unsafe {
            sw_native_atlas_layout_json(
                manifest.as_ptr(), manifest.len(), 128, 2, std::ptr::null_mut(), 0,
            )
        };
        assert!(required > 0);
        let mut output = vec![0u8; required as usize];
        let written = unsafe {
            sw_native_atlas_layout_json(
                manifest.as_ptr(), manifest.len(), 128, 2, output.as_mut_ptr(), output.len(),
            )
        };
        assert_eq!(written, required);
        let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(json["pages"][0]["regions"][0]["character_id"], 9);
    }


    #[test]
    fn validates_bitmap_and_timeline_manifests_through_c_abi() {
        let bitmap = br#"{
            "schema_version":1,"source":"asset.swf",
            "source_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "bitmap_count":0,"bitmaps":[]
        }"#;
        assert_eq!(unsafe { sw_native_asset_manifest_validate(bitmap.as_ptr(), bitmap.len()) }, 0);
        assert_eq!(unsafe { sw_native_asset_manifest_validate(std::ptr::null(), 0) }, -1);
        assert_eq!(unsafe { sw_native_asset_manifest_validate(b"{}".as_ptr(), 2) }, -2);
        let invalid_bitmap = bitmap.iter().copied().collect::<Vec<_>>();
        let invalid_bitmap = String::from_utf8(invalid_bitmap).unwrap().replace("\"schema_version\":1", "\"schema_version\":99");
        assert_eq!(unsafe { sw_native_asset_manifest_validate(invalid_bitmap.as_ptr(), invalid_bitmap.len()) }, -3);

        let timeline = br#"{
            "schema_version":1,"source":"asset.swf",
            "source_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "swf_version":10,"compression":"zlib",
            "root_timeline":{"sprite_id":null,"frame_count":0,"frames":[]},
            "sprites":[],"sprite_count":0
        }"#;
        assert_eq!(unsafe { sw_native_timeline_manifest_validate(timeline.as_ptr(), timeline.len()) }, 0);
        assert_eq!(unsafe { sw_native_timeline_manifest_validate(std::ptr::null(), 0) }, -1);
        assert_eq!(unsafe { sw_native_timeline_manifest_validate(b"{}".as_ptr(), 2) }, -2);
        let invalid_timeline = String::from_utf8(timeline.to_vec()).unwrap().replace("\"schema_version\":1", "\"schema_version\":99");
        assert_eq!(unsafe { sw_native_timeline_manifest_validate(invalid_timeline.as_ptr(), invalid_timeline.len()) }, -3);
    }

    #[test]
    fn native_session_c_abi_creates_orders_snapshots_and_restores_worlds() {
        let session = sw_native_session_create(
            12, 12, 100_000, 100_000, 100_000, 100_000, 100_000
        );
        assert!(!session.is_null());

        let mut building_id = 0u64;
        let placed = unsafe {
            sw_native_session_place_building(
                session, 1, 1, 1, 0, &mut building_id
            )
        };
        assert_eq!(placed, 0);
        assert!(building_id > 0);

        let mut unit_id = 0u64;
        let spawned = unsafe {
            sw_native_session_spawn_unit(
                session, 1007, 0, 0, 1, &mut unit_id
            )
        };
        assert_eq!(spawned, 0);
        assert!(unit_id > 0);
        assert_eq!(unsafe { sw_native_session_order_move(session, unit_id, 8, 8) }, 0);
        assert_eq!(unsafe { sw_native_session_advance_tick(session) }, 0);

        let save_required = unsafe {
            sw_native_session_save_json(session, std::ptr::null_mut(), 0)
        };
        assert!(save_required > 0);
        let mut save = vec![0u8; save_required as usize];
        let save_written = unsafe {
            sw_native_session_save_json(session, save.as_mut_ptr(), save.len())
        };
        assert_eq!(save_written, save_required);

        let snapshot_required = unsafe {
            sw_native_session_snapshot_json(session, std::ptr::null_mut(), 0)
        };
        assert!(snapshot_required > 0);
        let mut snapshot = vec![0u8; snapshot_required as usize];
        let snapshot_written = unsafe {
            sw_native_session_snapshot_json(session, snapshot.as_mut_ptr(), snapshot.len())
        };
        assert_eq!(snapshot_written, snapshot_required);
        let value: serde_json::Value = serde_json::from_slice(&snapshot).unwrap();
        assert_eq!(value["items"].as_array().unwrap().len(), 2);
        assert_eq!(value["tick"], 1);
        assert_eq!(value["experience"], 0);
        assert_eq!(value["level"], 1);

        let restored = unsafe {
            sw_native_session_load(save.as_ptr(), save.len())
        };
        assert!(!restored.is_null());
        let restored_snapshot_size = unsafe {
            sw_native_session_snapshot_json(restored, std::ptr::null_mut(), 0)
        };
        assert!(restored_snapshot_size > 0);
        let mut restored_snapshot = vec![0u8; restored_snapshot_size as usize];
        let restored_written = unsafe {
            sw_native_session_snapshot_json(
                restored, restored_snapshot.as_mut_ptr(), restored_snapshot.len()
            )
        };
        assert_eq!(restored_written, restored_snapshot_size);
        let restored_value: serde_json::Value =
            serde_json::from_slice(&restored_snapshot).unwrap();
        assert_eq!(restored_value["items"].as_array().unwrap().len(), 2);
        assert_eq!(restored_value["tick"], 1);

        unsafe {
            sw_native_session_destroy(restored);
            sw_native_session_destroy(session);
        }
    }

    #[test]
    fn exposes_building_collection_results_through_c_abi() {
        let session = sw_native_session_create(
            12, 12, 100_000, 100_000, 100_000, 100_000, 100_000
        );
        assert!(!session.is_null());
        let mut building_id = 0u64;
        let placed_at = 1_700_000_000_u64;
        assert_eq!(
            unsafe {
                sw_native_session_place_building_at(
                    session, 2, 2, 2, 0, placed_at, &mut building_id,
                )
            },
            0
        );

        let mut amount = 0i64;
        let mut resource_code = 0u8;
        let mut remaining = 0i64;
        let mut experience = 0u64;
        let mut cooldown = 0u64;
        let early_status = unsafe {
            sw_native_session_collect_building(
                session, building_id, placed_at + 1, &mut amount, &mut resource_code, &mut remaining,
                &mut experience, &mut cooldown,
            )
        };
        assert_eq!(early_status, -24);
        assert_eq!(cooldown, 4);

        let status = unsafe {
            sw_native_session_collect_building(
                session, building_id, placed_at + 5, &mut amount, &mut resource_code, &mut remaining,
                &mut experience, &mut cooldown,
            )
        };
        assert_eq!(status, 0);
        assert_eq!(amount, 150);
        assert_eq!(resource_code, 3);
        assert_eq!(remaining, -1);
        assert_eq!(experience, 7);
        assert_eq!(cooldown, 0);

        let cooldown_status = unsafe {
            sw_native_session_collect_building(
                session, building_id, placed_at + 5, &mut amount, &mut resource_code, &mut remaining,
                &mut experience, &mut cooldown,
            )
        };
        assert_eq!(cooldown_status, -18);
        assert_eq!(cooldown, 1);

        unsafe { sw_native_session_destroy(session); }
    }

    #[test]
    fn exposes_worker_assignment_and_claim_through_c_abi() {
        let session = sw_native_session_create(
            12, 12, 1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000
        );
        assert!(!session.is_null());

        let mut building_id = 0u64;
        let mut worker_id = 0u64;
        assert_eq!(
            unsafe {
                sw_native_session_place_building(
                    session, 2, 2, 2, 0, &mut building_id,
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                sw_native_session_spawn_unit(
                    session, 1001, 0, 0, 1, &mut worker_id,
                )
            },
            0
        );

        let started_at = 1_700_000_000_u64;
        assert_eq!(
            unsafe {
                sw_native_session_assign_worker(
                    session, worker_id, building_id, 1, 0, started_at,
                )
            },
            0
        );

        let mut amount = 0i64;
        let mut resource_code = 0u8;
        let mut result_building_id = 0u64;
        let mut remaining_seconds = 0u64;
        let early = unsafe {
            sw_native_session_claim_worker_production(
                session, worker_id, started_at + 299,
                &mut amount, &mut resource_code, &mut result_building_id,
                &mut remaining_seconds,
            )
        };
        assert_eq!(early, -33);
        assert_eq!(remaining_seconds, 1);

        let claimed = unsafe {
            sw_native_session_claim_worker_production(
                session, worker_id, started_at + 300,
                &mut amount, &mut resource_code, &mut result_building_id,
                &mut remaining_seconds,
            )
        };
        assert_eq!(claimed, 0);
        assert_eq!(amount, 37);
        assert_eq!(resource_code, 3);
        assert_eq!(result_building_id, building_id);
        unsafe { sw_native_session_destroy(session); }
    }

    #[test]
    fn exposes_source_catalog_json_through_the_c_abi() {
        let session = sw_native_session_create(
            12, 12, 100_000, 100_000, 100_000, 100_000, 100_000
        );
        assert!(!session.is_null());
        let required = unsafe {
            sw_native_session_catalog_json(session, std::ptr::null_mut(), 0)
        };
        assert!(required > 0);
        let mut bytes = vec![0u8; required as usize];
        let written = unsafe {
            sw_native_session_catalog_json(session, bytes.as_mut_ptr(), bytes.len())
        };
        assert_eq!(written, required);
        let catalog: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(catalog["schema_version"], 1);
        assert!(catalog["buildings"].as_array().unwrap().len() >= 400);
        assert!(catalog["units"].as_array().unwrap().len() >= 300);
        unsafe { sw_native_session_destroy(session); }
    }

    #[test]
    fn rejects_null_pointers_and_invalid_camera() {
        let source = sample_camera();
        let mut output = NativeScreenPoint::default();
        assert_eq!(unsafe { sw_native_camera_project(std::ptr::null(), 0.0, 0.0, &mut output) }, -1);
        assert_eq!(unsafe { sw_native_camera_project(&source, 0.0, 0.0, std::ptr::null_mut()) }, -1);
        let mut invalid = sample_camera(); invalid.zoom = f32::NAN;
        assert_eq!(unsafe { sw_native_camera_project(&invalid, 0.0, 0.0, &mut output) }, -2);
    }
}
