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

#ifdef __cplusplus
}
#endif

#endif