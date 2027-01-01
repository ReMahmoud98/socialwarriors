#include <jni.h>
#include <cstdint>
#include <cstddef>
#include <new>
#include <vector>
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

extern "C" JNIEXPORT jboolean JNICALL
Java_com_socialwars_nativehost_NativeBridge_projectInto(
    JNIEnv *env, jclass, jfloat center_x, jfloat center_y, jfloat zoom,
    jint viewport_width, jint viewport_height, jfloat tile_width, jfloat tile_height,
    jfloat world_x, jfloat world_y, jfloatArray output) {
    if (output == nullptr || env->GetArrayLength(output) < 2) return JNI_FALSE;
    SWNativeCamera camera{
        center_x, center_y, zoom,
        static_cast<uint32_t>(viewport_width),
        static_cast<uint32_t>(viewport_height),
        tile_width, tile_height
    };
    SWNativeScreenPoint point{};
    if (sw_native_camera_project(&camera, world_x, world_y, &point) != 0) {
        return JNI_FALSE;
    }
    const jfloat values[2] = {point.x, point.y};
    env->SetFloatArrayRegion(output, 0, 2, values);
    return env->ExceptionCheck() ? JNI_FALSE : JNI_TRUE;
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


static SWNativeSession *sessionFromHandle(jlong handle) {
    if (handle == 0) return nullptr;
    return reinterpret_cast<SWNativeSession *>(static_cast<intptr_t>(handle));
}

static jlong handleFromSession(SWNativeSession *session) {
    return static_cast<jlong>(reinterpret_cast<intptr_t>(session));
}

static jbyteArray sessionPayload(JNIEnv *env, SWNativeSession *session, bool snapshot) {
    if (session == nullptr) return nullptr;
    const intptr_t required = snapshot
        ? sw_native_session_snapshot_json(session, nullptr, 0)
        : sw_native_session_save_json(session, nullptr, 0);
    if (required <= 0) {
        if (!snapshot && required == -43 && !env->ExceptionCheck()) {
            jclass exceptionClass = env->FindClass("java/lang/IllegalStateException");
            if (exceptionClass != nullptr) {
                env->ThrowNew(exceptionClass, "World save exceeds the 16 MiB persistence limit");
            }
        }
        return nullptr;
    }
    if (required > 16 * 1024 * 1024) return nullptr;

    std::vector<uint8_t> bytes(static_cast<size_t>(required));
    const intptr_t written = snapshot
        ? sw_native_session_snapshot_json(session, bytes.data(), bytes.size())
        : sw_native_session_save_json(session, bytes.data(), bytes.size());
    if (written != required || env->ExceptionCheck()) return nullptr;

    jbyteArray output = env->NewByteArray(static_cast<jsize>(bytes.size()));
    if (output == nullptr) return nullptr;
    env->SetByteArrayRegion(
        output, 0, static_cast<jsize>(bytes.size()),
        reinterpret_cast<const jbyte *>(bytes.data())
    );
    if (env->ExceptionCheck()) return nullptr;
    return output;
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_createSession(
    JNIEnv *env, jclass, jint width, jint height, jlongArray resourceValues) {
    if (resourceValues == nullptr || env->GetArrayLength(resourceValues) != 5
        || width <= 0 || height <= 0) return 0;
    jlong values[5] = {};
    env->GetLongArrayRegion(resourceValues, 0, 5, values);
    if (env->ExceptionCheck()) return 0;

    SWNativeSession *session = sw_native_session_create(
        static_cast<uint32_t>(width), static_cast<uint32_t>(height),
        static_cast<int64_t>(values[0]), static_cast<int64_t>(values[1]),
        static_cast<int64_t>(values[2]), static_cast<int64_t>(values[3]),
        static_cast<int64_t>(values[4])
    );
    return handleFromSession(session);
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_loadSession(
    JNIEnv *env, jclass, jbyteArray saveJson) {
    if (saveJson == nullptr) return 0;
    const jsize length = env->GetArrayLength(saveJson);
    if (length <= 0 || length > 16 * 1024 * 1024) return 0;
    jbyte *bytes = env->GetByteArrayElements(saveJson, nullptr);
    if (bytes == nullptr) return 0;

    SWNativeSession *session = sw_native_session_load(
        reinterpret_cast<const uint8_t *>(bytes), static_cast<uintptr_t>(length)
    );
    env->ReleaseByteArrayElements(saveJson, bytes, JNI_ABORT);
    return handleFromSession(session);
}

extern "C" JNIEXPORT void JNICALL
Java_com_socialwars_nativehost_NativeBridge_destroySession(
    JNIEnv *, jclass, jlong handle) {
    sw_native_session_destroy(sessionFromHandle(handle));
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_placeBuilding(
    JNIEnv *, jclass, jlong handle, jlong definitionId, jint x, jint y,
    jint rotation, jlong placedAtUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || rotation < 0 || rotation > 255 || placedAtUnixSeconds < 0) return -1;
    uint64_t instanceId = 0;
    const int32_t status = placedAtUnixSeconds == 0
        ? sw_native_session_place_building(
            session, static_cast<int64_t>(definitionId), x, y,
            static_cast<uint8_t>(rotation), &instanceId
        )
        : sw_native_session_place_building_at(
            session, static_cast<int64_t>(definitionId), x, y,
            static_cast<uint8_t>(rotation), static_cast<uint64_t>(placedAtUnixSeconds),
            &instanceId
        );
    return status == 0 ? static_cast<jlong>(instanceId) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_moveBuilding(
    JNIEnv *, jclass, jlong handle, jlong instanceId, jint x, jint y) {
    if (instanceId <= 0) return -1;
    return sw_native_session_move_building(
        sessionFromHandle(handle), static_cast<uint64_t>(instanceId), x, y
    );
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_spawnUnit(
    JNIEnv *, jclass, jlong handle, jlong definitionId, jint x, jint y, jint owner) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || owner < 0 || owner > 255) return -1;
    uint64_t instanceId = 0;
    const int32_t status = sw_native_session_spawn_unit(
        session, static_cast<int64_t>(definitionId), x, y,
        static_cast<uint8_t>(owner), &instanceId
    );
    return status == 0 ? static_cast<jlong>(instanceId) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_trainUnit(
    JNIEnv *, jclass, jlong handle, jlong definitionId, jint x, jint y,
    jint owner, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || owner < 0 || owner > 255 || nowUnixSeconds <= 0) return -1;
    uint64_t instanceId = 0;
    const int32_t status = sw_native_session_train_unit(
        session, static_cast<int64_t>(definitionId), x, y,
        static_cast<uint8_t>(owner), static_cast<uint64_t>(nowUnixSeconds),
        &instanceId
    );
    return status == 0 ? static_cast<jlong>(instanceId) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_assignWorker(
    JNIEnv *, jclass, jlong handle, jlong workerId, jlong buildingId,
    jint owner, jint optionIndex, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || owner < 0 || owner > 255
        || optionIndex < 0 || nowUnixSeconds <= 0) return -1;
    return sw_native_session_assign_worker(
        session, static_cast<uint64_t>(workerId),
        static_cast<uint64_t>(buildingId), static_cast<uint8_t>(owner),
        static_cast<uint32_t>(optionIndex),
        static_cast<uint64_t>(nowUnixSeconds)
    );
}

extern "C" JNIEXPORT jlongArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_claimWorkerProduction(
    JNIEnv *env, jclass, jlong handle, jlong workerId, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    jlong values[5] = { -1, 0, 0, 0, 0 };
    if (session != nullptr && nowUnixSeconds > 0) {
        int64_t amount = 0;
        uint8_t resourceCode = 0;
        uint64_t buildingId = 0;
        uint64_t remainingSeconds = 0;
        const int32_t status = sw_native_session_claim_worker_production(
            session, static_cast<uint64_t>(workerId),
            static_cast<uint64_t>(nowUnixSeconds),
            &amount, &resourceCode, &buildingId, &remainingSeconds
        );
        values[0] = static_cast<jlong>(status);
        values[1] = static_cast<jlong>(amount);
        values[2] = static_cast<jlong>(resourceCode);
        values[3] = static_cast<jlong>(buildingId);
        values[4] = static_cast<jlong>(remainingSeconds);
    }
    jlongArray result = env->NewLongArray(5);
    if (result == nullptr) return nullptr;
    env->SetLongArrayRegion(result, 0, 5, values);
    if (env->ExceptionCheck()) return nullptr;
    return result;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_addInventoryItem(
    JNIEnv *, jclass, jlong handle, jlong itemId, jint quantity) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || itemId <= 0 || quantity <= 0) return -1;
    return sw_native_session_add_inventory_item(
        session, static_cast<int64_t>(itemId), static_cast<uint32_t>(quantity)
    );
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_removeInventoryItem(
    JNIEnv *, jclass, jlong handle, jlong itemId, jint quantity) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || itemId <= 0 || quantity <= 0) return -1;
    return sw_native_session_remove_inventory_item(
        session, static_cast<int64_t>(itemId), static_cast<uint32_t>(quantity)
    );
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_upgradeBuilding(
    JNIEnv *, jclass, jlong handle, jlong instanceId, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || instanceId <= 0 || nowUnixSeconds <= 0) return -1;
    int64_t targetDefinitionId = 0;
    const int32_t status = sw_native_session_upgrade_building(
        session, static_cast<uint64_t>(instanceId),
        static_cast<uint64_t>(nowUnixSeconds), &targetDefinitionId
    );
    return status == 0 ? static_cast<jlong>(targetDefinitionId)
        : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_orderMove(
    JNIEnv *, jclass, jlong handle, jlong unitId, jint x, jint y) {
    return sw_native_session_order_move(
        sessionFromHandle(handle), static_cast<uint64_t>(unitId), x, y
    );
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_orderAttack(
    JNIEnv *, jclass, jlong handle, jlong unitId, jlong targetBuildingId) {
    return sw_native_session_order_attack(
        sessionFromHandle(handle), static_cast<uint64_t>(unitId),
        static_cast<uint64_t>(targetBuildingId)
    );
}

extern "C" JNIEXPORT jlongArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_collectBuilding(
    JNIEnv *env, jclass, jlong handle, jlong buildingId, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    jlong values[6] = { -1, 0, 0, -1, 0, 0 };
    if (session != nullptr && nowUnixSeconds > 0) {
        int64_t amount = 0;
        uint8_t resourceCode = 0;
        int64_t remaining = -1;
        uint64_t experience = 0;
        uint64_t cooldownRemaining = 0;
        const int32_t status = sw_native_session_collect_building(
            session, static_cast<uint64_t>(buildingId),
            static_cast<uint64_t>(nowUnixSeconds),
            &amount, &resourceCode, &remaining, &experience, &cooldownRemaining
        );
        values[0] = static_cast<jlong>(status);
        values[1] = static_cast<jlong>(amount);
        values[2] = static_cast<jlong>(resourceCode);
        values[3] = static_cast<jlong>(remaining);
        values[4] = static_cast<jlong>(experience);
        values[5] = static_cast<jlong>(cooldownRemaining);
    }
    jlongArray result = env->NewLongArray(6);
    if (result == nullptr) return nullptr;
    env->SetLongArrayRegion(result, 0, 6, values);
    if (env->ExceptionCheck()) return nullptr;
    return result;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_advanceSessionTick(
    JNIEnv *, jclass, jlong handle) {
    return sw_native_session_advance_tick(sessionFromHandle(handle));
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_catalogSession(
    JNIEnv *env, jclass, jlong handle) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr) return nullptr;
    const intptr_t required = sw_native_session_catalog_json(session, nullptr, 0);
    if (required <= 0 || required > 8 * 1024 * 1024) return nullptr;
    std::vector<uint8_t> bytes(static_cast<size_t>(required));
    const intptr_t written = sw_native_session_catalog_json(
        session, bytes.data(), bytes.size()
    );
    if (written != required || env->ExceptionCheck()) return nullptr;
    jbyteArray output = env->NewByteArray(static_cast<jsize>(bytes.size()));
    if (output == nullptr) return nullptr;
    env->SetByteArrayRegion(
        output, 0, static_cast<jsize>(bytes.size()),
        reinterpret_cast<const jbyte *>(bytes.data())
    );
    if (env->ExceptionCheck()) return nullptr;
    return output;
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_saveSession(
    JNIEnv *env, jclass, jlong handle) {
    return sessionPayload(env, sessionFromHandle(handle), false);
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_snapshotSession(
    JNIEnv *env, jclass, jlong handle) {
    return sessionPayload(env, sessionFromHandle(handle), true);
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_loadLegacySession(
    JNIEnv *env, jclass, jbyteArray saveJson) {
    if (saveJson == nullptr) return 0;
    const jsize length = env->GetArrayLength(saveJson);
    if (length <= 0 || length > 16 * 1024 * 1024) return 0;
    jbyte *bytes = env->GetByteArrayElements(saveJson, nullptr);
    if (bytes == nullptr) return 0;

    SWNativeSession *session = sw_native_session_load_legacy(
        reinterpret_cast<const uint8_t *>(bytes), static_cast<uintptr_t>(length)
    );
    env->ReleaseByteArrayElements(saveJson, bytes, JNI_ABORT);
    return handleFromSession(session);
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_collectAllReady(
    JNIEnv *, jclass, jlong handle, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || nowUnixSeconds <= 0) return -1;
    uint32_t collectedCount = 0;
    const int32_t status = sw_native_session_collect_all_ready(
        session, static_cast<uint64_t>(nowUnixSeconds), &collectedCount
    );
    return status == 0 ? static_cast<jlong>(collectedCount) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_buyInventoryItem(
    JNIEnv *, jclass, jlong handle, jlong itemId, jint quantity) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || itemId <= 0 || quantity <= 0) return -1;
    return sw_native_session_buy_inventory_item(
        session, static_cast<int64_t>(itemId), static_cast<uint32_t>(quantity)
    );
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_enqueueTraining(
    JNIEnv *, jclass, jlong handle, jlong definitionId, jint x, jint y,
    jint owner, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || owner < 0 || owner > 255 || nowUnixSeconds <= 0) return -1;
    uint64_t queueId = 0;
    const int32_t status = sw_native_session_enqueue_training(
        session, static_cast<int64_t>(definitionId), x, y,
        static_cast<uint8_t>(owner), static_cast<uint64_t>(nowUnixSeconds),
        &queueId
    );
    return status == 0 ? static_cast<jlong>(queueId) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_cancelTraining(
    JNIEnv *, jclass, jlong handle, jlong queueId) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || queueId <= 0) return -1;
    return sw_native_session_cancel_training(session, static_cast<uint64_t>(queueId));
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_orderAttackUnit(
    JNIEnv *, jclass, jlong handle, jlong unitId, jlong targetUnitId) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || unitId <= 0 || targetUnitId <= 0) return -1;
    return sw_native_session_order_attack_unit(
        session, static_cast<uint64_t>(unitId), static_cast<uint64_t>(targetUnitId)
    );
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_startResearch(
    JNIEnv *env, jclass, jlong handle, jbyteArray techIdUtf8, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || techIdUtf8 == nullptr || nowUnixSeconds <= 0) return -1;
    const jsize length = env->GetArrayLength(techIdUtf8);
    if (length <= 0 || length > 1024) return -1;
    jbyte *bytes = env->GetByteArrayElements(techIdUtf8, nullptr);
    if (bytes == nullptr) return -1;
    const int32_t status = sw_native_session_start_research(
        session,
        reinterpret_cast<const uint8_t *>(bytes),
        static_cast<uintptr_t>(length),
        static_cast<uint64_t>(nowUnixSeconds)
    );
    env->ReleaseByteArrayElements(techIdUtf8, bytes, JNI_ABORT);
    return static_cast<jint>(status);
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_cancelResearch(
    JNIEnv *, jclass, jlong handle) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr) return -1;
    return static_cast<jint>(sw_native_session_cancel_research(session));
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_startCampaign(
    JNIEnv *, jclass, jlong handle, jint stageId, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || stageId <= 0 || nowUnixSeconds <= 0) return -1;
    return sw_native_session_start_campaign(
        session, static_cast<uint32_t>(stageId), static_cast<uint64_t>(nowUnixSeconds)
    );
}

extern "C" JNIEXPORT jint JNICALL
Java_com_socialwars_nativehost_NativeBridge_finishCampaign(
    JNIEnv *, jclass, jlong handle, jlong nowUnixSeconds) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || nowUnixSeconds <= 0) return -1;
    uint8_t rewardGranted = 0;
    const int32_t status = sw_native_session_finish_campaign(
        session, static_cast<uint64_t>(nowUnixSeconds), &rewardGranted
    );
    if (status != 0) return static_cast<jint>(status);
    return rewardGranted != 0 ? 1 : 0;
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_claimGoal(
    JNIEnv *, jclass, jlong handle, jlong goalId) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr || goalId <= 0) return -1;
    int64_t reward = 0;
    const int32_t status = sw_native_session_claim_goal(
        session, static_cast<int64_t>(goalId), &reward
    );
    return status == 0 ? static_cast<jlong>(reward) : static_cast<jlong>(status);
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_socialwars_nativehost_NativeBridge_worldChecksum(
    JNIEnv *, jclass, jlong handle) {
    SWNativeSession *session = sessionFromHandle(handle);
    if (session == nullptr) return 0;
    return static_cast<jlong>(sw_native_session_world_checksum(session));
}

extern "C" JNIEXPORT jlongArray JNICALL
Java_com_socialwars_nativehost_NativeBridge_applyCommandJson(
    JNIEnv *env, jclass, jlong handle, jbyteArray commandJson) {
    SWNativeSession *session = sessionFromHandle(handle);
    jlong values[2] = { -1, 0 };
    if (session != nullptr && commandJson != nullptr) {
        const jsize length = env->GetArrayLength(commandJson);
        if (length > 0 && length <= 1024 * 1024) {
            jbyte *bytes = env->GetByteArrayElements(commandJson, nullptr);
            if (bytes != nullptr) {
                uint64_t checksumAfter = 0;
                const int32_t status = sw_native_session_apply_command_json(
                    session,
                    reinterpret_cast<const uint8_t *>(bytes),
                    static_cast<uintptr_t>(length),
                    &checksumAfter
                );
                env->ReleaseByteArrayElements(commandJson, bytes, JNI_ABORT);
                values[0] = static_cast<jlong>(status);
                values[1] = static_cast<jlong>(checksumAfter);
            }
        }
    }
    jlongArray result = env->NewLongArray(2);
    if (result == nullptr) return nullptr;
    env->SetLongArrayRegion(result, 0, 2, values);
    if (env->ExceptionCheck()) return nullptr;
    return result;
}

