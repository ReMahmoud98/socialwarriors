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


static jint validateManifest(JNIEnv *env, jbyteArray manifest, bool timeline) {
    if (manifest == nullptr) return -1;
    const jsize length = env->GetArrayLength(manifest);
    if (length <= 0 || length > 32 * 1024 * 1024) return -1;
    jbyte *bytes = env->GetByteArrayElements(manifest, nullptr);
    if (bytes == nullptr) return -1;
    const auto *data = reinterpret_cast<const uint8_t *>(bytes);
    const int32_t status = timeline
        ? sw_native_timeline_manifest_validate(data, static_cast<uintptr_t>(length))
        : sw_native_asset_manifest_validate(data, static_cast<uintptr_t>(length));
    env->ReleaseByteArrayElements(manifest, bytes, JNI_ABORT);
    return static_cast<jint>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_validateBitmapManifest(
    JNIEnv *env, jclass, jbyteArray manifest) {
    return validateManifest(env, manifest, false);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_validateTimelineManifest(
    JNIEnv *env, jclass, jbyteArray manifest) {
    return validateManifest(env, manifest, true);
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_buildAtlasLayout(
    JNIEnv *env, jclass, jbyteArray manifest, jint max_texture_size, jint padding) {
    if (manifest == nullptr || max_texture_size <= 0 || padding < 0) return nullptr;
    const jsize length = env->GetArrayLength(manifest);
    if (length <= 0 || length > 32 * 1024 * 1024) return nullptr;
    jbyte *bytes = env->GetByteArrayElements(manifest, nullptr);
    if (bytes == nullptr) return nullptr;
    const auto *data = reinterpret_cast<const uint8_t *>(bytes);
    const intptr_t required = sw_native_atlas_layout_json(
        data, static_cast<uintptr_t>(length),
        static_cast<uint32_t>(max_texture_size), static_cast<uint32_t>(padding),
        nullptr, 0
    );
    if (required <= 0 || required > 8 * 1024 * 1024) {
        env->ReleaseByteArrayElements(manifest, bytes, JNI_ABORT);
        return nullptr;
    }
    jbyteArray result = env->NewByteArray(static_cast<jsize>(required));
    if (result == nullptr) {
        env->ReleaseByteArrayElements(manifest, bytes, JNI_ABORT);
        return nullptr;
    }
    jbyte *output = env->GetByteArrayElements(result, nullptr);
    if (output == nullptr) {
        env->ReleaseByteArrayElements(manifest, bytes, JNI_ABORT);
        return nullptr;
    }
    const intptr_t written = sw_native_atlas_layout_json(
        data, static_cast<uintptr_t>(length),
        static_cast<uint32_t>(max_texture_size), static_cast<uint32_t>(padding),
        reinterpret_cast<uint8_t *>(output), static_cast<uintptr_t>(required)
    );
    env->ReleaseByteArrayElements(result, output, 0);
    env->ReleaseByteArrayElements(manifest, bytes, JNI_ABORT);
    if (written != required || env->ExceptionCheck()) return nullptr;
    return result;
}
