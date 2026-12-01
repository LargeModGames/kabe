//! The surface of one output and the renderer that draws on it.

use crate::render::{RenderError, Renderer};
use crate::shader::{Source, Uniforms};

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
    /// Configures `surface` for `size` in pixels and builds a renderer for `source`.
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: [u32; 2],
        source: Source<'_>,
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
        let renderer = Renderer::new(device.clone(), queue.clone(), config.format, source)?;
        Ok(Self {
            surface,
            config,
            device,
            queue,
            renderer,
        })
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
