//! Stable C ABI for the future Android/JNI host.
//! The bridge exposes plain C-compatible values and does not own caller memory.

use crate::render::Camera;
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
    fn rejects_null_pointers_and_invalid_camera() {
        let source = sample_camera();
        let mut output = NativeScreenPoint::default();
        assert_eq!(unsafe { sw_native_camera_project(std::ptr::null(), 0.0, 0.0, &mut output) }, -1);
        assert_eq!(unsafe { sw_native_camera_project(&source, 0.0, 0.0, std::ptr::null_mut()) }, -1);
        let mut invalid = sample_camera(); invalid.zoom = f32::NAN;
        assert_eq!(unsafe { sw_native_camera_project(&invalid, 0.0, 0.0, &mut output) }, -2);
    }
}
