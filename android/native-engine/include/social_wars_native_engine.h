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

#ifdef __cplusplus
}
#endif

#endif