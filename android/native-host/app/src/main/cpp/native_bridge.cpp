#include <jni.h>
#include <cstdint>
#include <cstddef>
#include <new>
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

extern "C" JNIEXPORT jfloatArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_projectGrid(
    JNIEnv *env, jclass, jfloat center_x, jfloat center_y, jfloat zoom,
    jint viewport_width, jint viewport_height, jfloat tile_width, jfloat tile_height,
    jfloatArray world_x, jfloatArray world_y) {
    if (world_x == nullptr || world_y == nullptr) return nullptr;
    const jsize count = env->GetArrayLength(world_x);
    if (count != env->GetArrayLength(world_y) || count > 8192) return nullptr;

    jfloat *xs = env->GetFloatArrayElements(world_x, nullptr);
    jfloat *ys = env->GetFloatArrayElements(world_y, nullptr);
    if (xs == nullptr || ys == nullptr) {
        if (xs != nullptr) env->ReleaseFloatArrayElements(world_x, xs, JNI_ABORT);
        if (ys != nullptr) env->ReleaseFloatArrayElements(world_y, ys, JNI_ABORT);
        return nullptr;
    }

    SWNativeCamera camera{
        center_x, center_y, zoom,
        static_cast<uint32_t>(viewport_width),
        static_cast<uint32_t>(viewport_height),
        tile_width, tile_height
    };
    jfloatArray result = env->NewFloatArray(count * 2);
    if (result == nullptr) {
        env->ReleaseFloatArrayElements(world_x, xs, JNI_ABORT);
        env->ReleaseFloatArrayElements(world_y, ys, JNI_ABORT);
        return nullptr;
    }
    jfloat *points = new (std::nothrow) jfloat[static_cast<size_t>(count) * 2];
    if (points == nullptr) {
        env->ReleaseFloatArrayElements(world_x, xs, JNI_ABORT);
        env->ReleaseFloatArrayElements(world_y, ys, JNI_ABORT);
        return nullptr;
    }
    bool valid = true;
    for (jsize i = 0; i < count; ++i) {
        SWNativeScreenPoint point{};
        if (sw_native_camera_project(&camera, xs[i], ys[i], &point) != 0) {
            valid = false;
            break;
        }
        points[2 * i] = point.x;
        points[2 * i + 1] = point.y;
    }
    env->ReleaseFloatArrayElements(world_x, xs, JNI_ABORT);
    env->ReleaseFloatArrayElements(world_y, ys, JNI_ABORT);
    if (valid) env->SetFloatArrayRegion(result, 0, count * 2, points);
    delete[] points;
    if (!valid || env->ExceptionCheck()) return nullptr;
    return result;
}
