//! Stable C ABI for the future Android/JNI host.
//! The bridge exposes plain C-compatible values and does not own caller memory.

use crate::assets::AssetManifest;
use crate::atlas::pack_manifest_json;
use crate::render::Camera;
use crate::timeline::TimelineManifest;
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
    fn rejects_null_pointers_and_invalid_camera() {
        let source = sample_camera();
        let mut output = NativeScreenPoint::default();
        assert_eq!(unsafe { sw_native_camera_project(std::ptr::null(), 0.0, 0.0, &mut output) }, -1);
        assert_eq!(unsafe { sw_native_camera_project(&source, 0.0, 0.0, std::ptr::null_mut()) }, -1);
        let mut invalid = sample_camera(); invalid.zoom = f32::NAN;
        assert_eq!(unsafe { sw_native_camera_project(&invalid, 0.0, 0.0, &mut output) }, -2);
    }
}
