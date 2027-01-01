//! Camera projection and renderer-neutral draw-list preparation.
//!
//! This module contains no graphics API calls. It prepares stable, culled draw commands for
//! the later Android OpenGL ES 2.0 host.

use crate::RenderItem;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub center_x: f32,
    pub center_y: f32,
    pub zoom: f32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub tile_width: f32,
    pub tile_height: f32,
}

impl Camera {
    pub fn validate(self) -> Result<Self, RenderError> {
        if !self.center_x.is_finite() || !self.center_y.is_finite()
            || !self.zoom.is_finite() || self.zoom <= 0.0
            || self.viewport_width == 0 || self.viewport_height == 0
            || !self.tile_width.is_finite() || self.tile_width <= 0.0
            || !self.tile_height.is_finite() || self.tile_height <= 0.0
        {
            return Err(RenderError::InvalidCamera);
        }
        Ok(self)
    }

    /// Project isometric world-grid coordinates into viewport pixel coordinates.
    pub fn project(self, world_x: f32, world_y: f32) -> Result<ScreenPoint, RenderError> {
        self.validate()?;
        if !world_x.is_finite() || !world_y.is_finite() {
            return Err(RenderError::InvalidCoordinate);
        }
        let dx = world_x - self.center_x;
        let dy = world_y - self.center_y;
        let iso_x = (dx - dy) * self.tile_width * 0.5;
        let iso_y = (dx + dy) * self.tile_height * 0.5;
        Ok(ScreenPoint {
            x: self.viewport_width as f32 * 0.5 + iso_x * self.zoom,
            y: self.viewport_height as f32 * 0.5 + iso_y * self.zoom,
        })
    }

    pub fn visible_world_bounds(self, margin_tiles: f32) -> Result<WorldBounds, RenderError> {
        self.validate()?;
        if !margin_tiles.is_finite() || margin_tiles < 0.0 {
            return Err(RenderError::InvalidCoordinate);
        }
        // Conservative bounds for a rotated isometric viewport.
        let half_w = self.viewport_width as f32 / (self.tile_width * self.zoom);
        let half_h = self.viewport_height as f32 / (self.tile_height * self.zoom);
        let radius = half_w + half_h + margin_tiles;
        Ok(WorldBounds {
            min_x: self.center_x - radius,
            min_y: self.center_y - radius,
            max_x: self.center_x + radius,
            max_y: self.center_y + radius,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteSize {
    pub width: f32,
    pub height: f32,
    /// Vertical offset from the projected grid anchor, in source pixels.
    pub anchor_y: f32,
}

impl SpriteSize {
    pub fn validate(self) -> Result<Self, RenderError> {
        if !self.width.is_finite() || !self.height.is_finite()
            || !self.anchor_y.is_finite() || self.width <= 0.0 || self.height <= 0.0
        {
            return Err(RenderError::InvalidSpriteSize);
        }
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawCommand {
    pub instance_id: u64,
    pub owner: u8,
    pub sprite_key: String,
    pub animation: String,
    pub screen_x: f32,
    pub screen_y: f32,
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    pub layer: i16,
    pub health: u32,
    pub max_health: u32,
    pub domain: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    InvalidCamera,
    InvalidCoordinate,
    InvalidSpriteSize,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for RenderError {}

/// Convert a sorted world scene into viewport-relative sprite commands.
/// Missing sprite metadata is skipped rather than guessed or rendered at a fake size.
pub fn build_draw_list(
    scene: &[RenderItem],
    camera: Camera,
    sprite_sizes: &BTreeMap<String, SpriteSize>,
    cull_margin_tiles: f32,
) -> Result<Vec<DrawCommand>, RenderError> {
    camera.validate()?;
    let bounds = camera.visible_world_bounds(cull_margin_tiles)?;
    let mut commands = Vec::with_capacity(scene.len());
    for item in scene {
        if item.world_x < bounds.min_x || item.world_x > bounds.max_x
            || item.world_y < bounds.min_y || item.world_y > bounds.max_y
        {
            continue;
        }
        let Some(size) = sprite_sizes.get(&item.sprite_key).copied() else {
            continue;
        };
        size.validate()?;
        let anchor = camera.project(item.world_x, item.world_y)?;
        commands.push(DrawCommand {
            instance_id: item.instance_id,
            owner: item.owner,
            sprite_key: item.sprite_key.clone(),
            animation: item.animation.clone(),
            screen_x: anchor.x - size.width * camera.zoom * 0.5,
            screen_y: anchor.y - size.anchor_y * camera.zoom,
            width: size.width * camera.zoom,
            height: size.height * camera.zoom,
            depth: item.world_x + item.world_y,
            layer: item.layer,
            health: item.health,
            max_health: item.max_health,
            domain: item.domain,
        });
    }
    commands.sort_by(|a, b| a.depth.total_cmp(&b.depth)
        .then(a.layer.cmp(&b.layer))
        .then(a.instance_id.cmp(&b.instance_id)));
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera {
            center_x: 0.0, center_y: 0.0, zoom: 1.0,
            viewport_width: 800, viewport_height: 600,
            tile_width: 64.0, tile_height: 32.0,
        }
    }

    fn item(id: u64, key: &str, x: f32, y: f32) -> RenderItem {
        RenderItem {
            instance_id: id, owner: crate::PLAYER_SELF, sprite_key: key.to_owned(),
            world_x: x, world_y: y, footprint_width: 1, footprint_height: 1,
            layer: 0, animation: "idle".to_owned(),
            health: 100, max_health: 100, domain: 0,
        }
    }

    #[test]
    fn isometric_projection_maps_origin_to_viewport_center() {
        let point = camera().project(0.0, 0.0).unwrap();
        assert_eq!(point, ScreenPoint { x: 400.0, y: 300.0 });
        let east = camera().project(1.0, 0.0).unwrap();
        let south = camera().project(0.0, 1.0).unwrap();
        assert_eq!(east, ScreenPoint { x: 432.0, y: 316.0 });
        assert_eq!(south, ScreenPoint { x: 368.0, y: 316.0 });
    }

    #[test]
    fn camera_pan_and_zoom_change_projected_positions() {
        let mut moved = camera();
        moved.center_x = 2.0;
        moved.zoom = 2.0;
        let point = moved.project(3.0, 0.0).unwrap();
        assert_eq!(point, ScreenPoint { x: 464.0, y: 332.0 });
    }

    #[test]
    fn draw_list_culls_unknown_and_offscreen_sprites_and_sorts_depth() {
        let mut sizes = BTreeMap::new();
        sizes.insert("house".to_owned(), SpriteSize { width: 80.0, height: 100.0, anchor_y: 90.0 });
        let scene = vec![
            item(2, "house", 1.0, 2.0),
            item(1, "house", 0.0, 1.0),
            item(3, "missing", 0.0, 0.0),
            item(4, "house", 500.0, 500.0),
        ];
        let list = build_draw_list(&scene, camera(), &sizes, 0.0).unwrap();
        assert_eq!(list.iter().map(|draw| draw.instance_id).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(list[0].width, 80.0);
        assert_eq!(list[0].height, 100.0);
    }

    #[test]
    fn draw_commands_preserve_original_player_ownership() {
        let mut sizes = BTreeMap::new();
        sizes.insert("house".to_owned(), SpriteSize {
            width: 32.0, height: 32.0, anchor_y: 24.0,
        });
        let scene = vec![
            RenderItem {
                instance_id: 9, owner: crate::PLAYER_NEUTRAL,
                sprite_key: "house".to_owned(), world_x: 0.0, world_y: 0.0,
                footprint_width: 1, footprint_height: 1, layer: 0,
                animation: "idle".to_owned(),
                health: 100, max_health: 100, domain: 0,
            },
            RenderItem {
                instance_id: 10, owner: crate::PLAYER_ENEMY,
                sprite_key: "house".to_owned(), world_x: 1.0, world_y: 0.0,
                footprint_width: 1, footprint_height: 1, layer: 0,
                animation: "idle".to_owned(),
                health: 100, max_health: 100, domain: 0,
            },
        ];
        let list = build_draw_list(&scene, camera(), &sizes, 0.0).unwrap();
        assert_eq!(list.iter().map(|item| item.owner).collect::<Vec<_>>(),
                   vec![crate::PLAYER_NEUTRAL, crate::PLAYER_ENEMY]);
    }

    #[test]
    fn rejects_invalid_camera_and_sprite_metadata() {
        let mut invalid = camera();
        invalid.zoom = f32::NAN;
        assert_eq!(invalid.project(0.0, 0.0), Err(RenderError::InvalidCamera));
        let mut sizes = BTreeMap::new();
        sizes.insert("house".to_owned(), SpriteSize { width: 0.0, height: 10.0, anchor_y: 0.0 });
        assert_eq!(
            build_draw_list(&[item(1, "house", 0.0, 0.0)], camera(), &sizes, 0.0),
            Err(RenderError::InvalidSpriteSize)
        );
    }
}
