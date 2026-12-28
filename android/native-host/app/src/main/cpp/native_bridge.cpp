#include <jni.h>
#include <cstdint>
#include "social_wars_native_engine.h"

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_protocolVersion(JNIEnv *, jclass) {
    return static_cast<jint>(sw_native_engine_protocol_version());
}

extern "C" JNIEXPORT jfloatArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_project(
    JNIEnv *env, jclass, jfloat center_x, jfloat center_y, jfloat zoom,
    jint viewport_width, jint viewport_height, jfloat tile_width, jfloat tile_height,
    jfloat world_x, jfloat world_y) {
    SWNativeCamera camera{
        center_x, center_y, zoom,
        static_cast<uint32_t>(viewport_width),
        static_cast<uint32_t>(viewport_height),
        tile_width, tile_height
    };
    SWNativeScreenPoint point{};
    if (sw_native_camera_project(&camera, world_x, world_y, &point) != 0) {
        return nullptr;
    }
    const jfloat values[2] = {point.x, point.y};
    jfloatArray result = env->NewFloatArray(2);
    if (result == nullptr) return nullptr;
    env->SetFloatArrayRegion(result, 0, 2, values);
    return result;
}
