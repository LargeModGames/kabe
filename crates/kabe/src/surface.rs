//! The surface of one output and the renderer that draws on it.

use std::num::NonZeroU32;

use crate::aa::Aa;
use crate::render::{Area, RenderError, Renderer};
use crate::shader::{Source, Uniforms};

/// The render scale that draws each pixel of a monitor, in percent.
pub const FULL_SCALE: NonZeroU32 = NonZeroU32::new(100).unwrap();

/// The size of the picture for a monitor of `size` pixels at a render scale in percent.
#[must_use]
pub fn scaled(size: [u32; 2], percent: NonZeroU32) -> [u32; 2] {
    size.map(|side| (u64::from(side) * u64::from(percent.get()) / 100).max(1) as u32)
}

/// A configured surface with a renderer for its format.
#[derive(Debug)]
pub struct Target {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

impl Target {
    /// Configures `surface` for `size` in pixels and builds a renderer for `source` that
    /// smooths its picture with `aa`.
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: [u32; 2],
        source: Source<'_>,
        aa: Aa,
    ) -> Result<Self, RenderError> {
        let mut config = surface
            .get_default_config(adapter, size[0], size[1])
            .ok_or(RenderError::Surface)?;
        // A shader writes display values, so the format must not encode them again.
        let unorm = wgpu::TextureFormat::Bgra8Unorm;
        if surface.get_capabilities(adapter).formats.contains(&unorm) {
            config.format = unorm;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);
        let renderer = Renderer::with_aa(device.clone(), queue.clone(), config.format, source, aa)?;
        Ok(Self {
            surface,
            config,
            device,
            queue,
            renderer,
        })
    }

    /// Draws another wallpaper from the next frame on. An error keeps the old one.
    pub fn set_shader(&mut self, source: Source<'_>) -> Result<(), RenderError> {
        self.renderer.set_shader(source)
    }

    /// Smooths the picture with `aa` from the next frame on. The answer says if the shader
    /// must be set again.
    pub fn set_aa(&mut self, aa: Aa) -> bool {
        self.renderer.set_aa(aa)
    }

    /// Replaces the text lines and the pictures of the wallpaper, with no new shader.
    pub fn set_layers(&mut self, source: Source<'_>) {
        self.renderer.set_layers(source.lines, source.pictures);
    }

    /// The part of the picture that no bar of the system covers.
    #[must_use]
    pub fn area(&self) -> Area {
        self.renderer.area()
    }

    /// Sets the part of the picture that no bar of the system covers. The answer says if it
    /// changed.
    pub fn set_area(&mut self, area: Area) -> bool {
        self.renderer.set_area(area)
    }

    /// Changes the size of the surface to `size` in pixels.
    pub fn resize(&mut self, size: [u32; 2]) {
        [self.config.width, self.config.height] = size;
        self.surface.configure(&self.device, &self.config);
    }

    /// Draws one frame and presents it. Returns `false` when the surface gave no texture.
    pub fn draw(&mut self, uniforms: &Uniforms) -> Result<bool, RenderError> {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok(false);
            }
            _ => return Ok(false),
        };
        self.renderer.render(&texture.texture, uniforms)?;
        self.queue.present(texture);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_render_scale_makes_each_side_smaller_and_never_empty() {
        let percent = |percent| NonZeroU32::new(percent).unwrap();
        assert_eq!(scaled([2560, 1440], FULL_SCALE), [2560, 1440]);
        assert_eq!(scaled([2560, 1440], percent(50)), [1280, 720]);
        assert_eq!(scaled([1920, 1080], percent(75)), [1440, 810]);
        assert_eq!(scaled([1921, 1081], percent(50)), [960, 540]);
        assert_eq!(scaled([1920, 1080], percent(1)), [19, 10]);
        assert_eq!(scaled([50, 1], percent(1)), [1, 1]);
        assert_eq!(scaled([u32::MAX, 1], FULL_SCALE), [u32::MAX, 1]);
    }
}
