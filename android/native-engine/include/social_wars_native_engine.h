#ifndef SOCIAL_WARS_NATIVE_ENGINE_H
#define SOCIAL_WARS_NATIVE_ENGINE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SWNativeCamera {
    float center_x;
    float center_y;
    float zoom;
    uint32_t viewport_width;
    uint32_t viewport_height;
    float tile_width;
    float tile_height;
} SWNativeCamera;

typedef struct SWNativeScreenPoint {
    float x;
    float y;
} SWNativeScreenPoint;

uint32_t sw_native_engine_protocol_version(void);
int32_t sw_native_camera_project(const SWNativeCamera *camera, float world_x, float world_y, SWNativeScreenPoint *output);

/* Validate extracted bitmap/timeline manifests before loading them in the native host.
 * Returns 0 on success, -1 for invalid pointer/length, -2 for invalid JSON,
 * and -3 for invalid schema/data.
 */
int32_t sw_native_asset_manifest_validate(const uint8_t *manifest, uintptr_t manifest_len);
int32_t sw_native_timeline_manifest_validate(const uint8_t *manifest, uintptr_t manifest_len);

/*
 * Produces a JSON atlas layout from an extracted bitmap manifest.
 * Returns required/output bytes on success, -1 for invalid pointers/length,
 * -2 for an invalid manifest, and -3 for layout/serialization errors.
 * Call once with output=NULL and capacity=0 to query the required buffer size.
 */
intptr_t sw_native_atlas_layout_json(
    const uint8_t *manifest,
    uintptr_t manifest_len,
    uint32_t max_texture_size,
    uint32_t padding,
    uint8_t *output,
    uintptr_t output_capacity
);


/* Stateful gameplay session. Negative status codes identify invalid or rejected commands. */
typedef struct SWNativeSession SWNativeSession;

/* Session command status values:
 *  0 success; -1 invalid handle/argument; -2 out of bounds; -3 occupied;
 * -4 insufficient resources; -5 missing unit; -6 missing target; -7 no path;
 * -8 path search limit; -9 missing building definition; -10 missing unit definition;
 * -11 catalogue/save/other internal error; -12 missing building instance;
 * -13 nothing to collect; -14 collection limit reached; -15 resource overflow;
 * -16 definition mismatch; -17 collection counter overflow; -18 cooldown;
 * -19 invalid timestamp; -20 experience overflow; -22 level requirement not met;
 * -23 no eligible training facility; -24 building is under construction;
 * -25 construction timestamp overflow; -44 unit is not player-owned;
 * -45 attack target is owned by the attacking player; -46 player population limit reached;
 * -47 storage cap reached; -48 invalid/replayed verified command;
 * -49 research unavailable/active/completed; -50 campaign locked/active/inactive;
 * -51 goal missing or already claimed; -52 training queue full or item missing;
 * -53 legacy save import error; -54 goal requirements not completed yet.
 */
SWNativeSession *sw_native_session_create(
    uint32_t width, uint32_t height,
    int64_t gold, int64_t cash, int64_t wood, int64_t oil, int64_t steel
);
SWNativeSession *sw_native_session_load(const uint8_t *save_json, uintptr_t save_len);
SWNativeSession *sw_native_session_load_legacy(const uint8_t *save_json, uintptr_t save_len);
void sw_native_session_destroy(SWNativeSession *session);
/* Seed a pre-existing building into a scenario without player XP or a build timer. */
int32_t sw_native_session_place_building(
    SWNativeSession *session, int64_t definition_id, int32_t x, int32_t y,
    uint8_t rotation_quadrants, uint64_t *output_instance_id
);
/* Player placement: enforce level unlocks and start source construction/activation timers. */
int32_t sw_native_session_place_building_at(
    SWNativeSession *session, int64_t definition_id, int32_t x, int32_t y,
    uint8_t rotation_quadrants, uint64_t placed_at_unix_seconds,
    uint64_t *output_instance_id
);
/* Original map-item move semantics: retain state and change only its grid position.
 * Returns 0 on success, -1 invalid session/ID, -2 out of bounds,
 * -3 occupied destination, and -12 missing building instance.
 */
int32_t sw_native_session_move_building(
    SWNativeSession *session, uint64_t instance_id, int32_t x, int32_t y
);

/* Seed a pre-existing unit into a scenario without granting player training XP. */
int32_t sw_native_session_spawn_unit(
    SWNativeSession *session, int64_t definition_id, int32_t x, int32_t y,
    uint8_t owner, uint64_t *output_instance_id
);
/* Player-facing training command; enforces the unit level and placed facility. */
int32_t sw_native_session_train_unit(
    SWNativeSession *session, int64_t definition_id, int32_t x, int32_t y,
    uint8_t owner, uint64_t now_unix_seconds, uint64_t *output_instance_id
);
/* Assign an eligible owned worker to a completed resource depot.
 * option_index selects one of the imported source COLLECT_MINUTES/MULTIPLIER pairs.
 */
int32_t sw_native_session_assign_worker(
    SWNativeSession *session, uint64_t worker_id, uint64_t building_id,
    uint8_t owner, uint32_t option_index, uint64_t now_unix_seconds
);
/* Claim a completed worker shift; resource codes match collect_building above.
 * A -33 result indicates the shift is still running and writes remaining seconds.
 */
int32_t sw_native_session_claim_worker_production(
    SWNativeSession *session, uint64_t worker_id, uint64_t now_unix_seconds,
    int64_t *output_amount, uint8_t *output_resource_code,
    uint64_t *output_building_id, uint64_t *output_remaining_seconds
);
/* Add a source inventory item from a trusted reward/quest transaction. */
int32_t sw_native_session_add_inventory_item(
    SWNativeSession *session, int64_t item_id, uint32_t quantity
);
/* Consume owned inventory in a trusted quest, purchase, or reward transaction. */
int32_t sw_native_session_remove_inventory_item(
    SWNativeSession *session, int64_t item_id, uint32_t quantity
);
/* Execute the source-linked building upgrade and return the target catalogue ID. */
int32_t sw_native_session_upgrade_building(
    SWNativeSession *session, uint64_t instance_id, uint64_t now_unix_seconds,
    int64_t *output_definition_id
);
int32_t sw_native_session_order_move(
    SWNativeSession *session, uint64_t unit_id, int32_t x, int32_t y
);
int32_t sw_native_session_order_attack(
    SWNativeSession *session, uint64_t unit_id, uint64_t target_building_id
);
/* Collects a ready building's configured resource reward and XP.
 * Caller supplies current Unix time in seconds. Resource codes: 1 gold,
 * 2 cash, 3 wood, 4 oil, 5 steel. output_remaining=-1 means unlimited.
 * A -18 result indicates cooldown; output_cooldown_remaining has seconds left.
 */
int32_t sw_native_session_collect_building(
    SWNativeSession *session,
    uint64_t building_id,
    uint64_t now_unix_seconds,
    int64_t *output_amount,
    uint8_t *output_resource_code,
    int64_t *output_remaining,
    uint64_t *output_experience,
    uint64_t *output_cooldown_remaining
);
int32_t sw_native_session_advance_tick(SWNativeSession *session);

int32_t sw_native_session_collect_all_ready(
    SWNativeSession *session, uint64_t now_unix_seconds, uint32_t *output_count
);
int32_t sw_native_session_buy_inventory_item(
    SWNativeSession *session, int64_t item_id, uint32_t quantity
);
int32_t sw_native_session_enqueue_training(
    SWNativeSession *session, int64_t definition_id, int32_t x, int32_t y,
    uint8_t owner, uint64_t now_unix_seconds, uint64_t *output_queue_id
);
int32_t sw_native_session_cancel_training(SWNativeSession *session, uint64_t queue_id);
int32_t sw_native_session_order_attack_unit(
    SWNativeSession *session, uint64_t unit_id, uint64_t target_unit_id
);
int32_t sw_native_session_start_research(
    SWNativeSession *session, const uint8_t *tech_id, uintptr_t tech_id_len, uint64_t now_unix_seconds
);
int32_t sw_native_session_cancel_research(SWNativeSession *session);
int32_t sw_native_session_start_campaign(
    SWNativeSession *session, uint32_t stage_id, uint64_t now_unix_seconds
);
int32_t sw_native_session_finish_campaign(
    SWNativeSession *session, uint64_t now_unix_seconds, uint8_t *output_reward_granted
);
int32_t sw_native_session_claim_goal(
    SWNativeSession *session, int64_t goal_id, int64_t *output_reward
);
uint64_t sw_native_session_world_checksum(const SWNativeSession *session);
int32_t sw_native_session_apply_command_json(
    SWNativeSession *session, const uint8_t *command_json, uintptr_t command_len,
    uint64_t *output_checksum_after
);

/* JSON outputs use a size-query call with output=NULL and capacity=0.
 * The function returns required bytes, or a negative status on error.
 */
/* Read the source build and unit catalog. Uses the same size-query buffer contract. */
intptr_t sw_native_session_catalog_json(
    const SWNativeSession *session, uint8_t *output, uintptr_t output_capacity
);
intptr_t sw_native_session_save_json(
    const SWNativeSession *session, uint8_t *output, uintptr_t output_capacity
);
intptr_t sw_native_session_snapshot_json(
    SWNativeSession *session, uint8_t *output, uintptr_t output_capacity
);

#ifdef __cplusplus
}
#endif

#endif