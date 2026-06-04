use std::sync::Arc;

use anyhow::{anyhow, Result};
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::config::settings::Theme;
use crate::layout::geometry::Rect;
use crate::render::pipeline::PanePipeline;
use crate::render::text::{Overlay, TextStage};
use crate::terminal::grid::GridSnapshot;

/// Color translúcido del resaltado de selección (RGBA premultiplicado por alpha).
const SELECTION_COLOR: [f32; 4] = [0.30, 0.50, 0.85, 0.38];

/// Borde del panel en focus mode: ámbar opaco, contrasta con negro y verde.
const SPOTLIGHT_BORDER_COLOR: [f32; 4] = [1.0, 0.62, 0.10, 1.0];

pub struct Spotlight {
    pub rect: Rect,
    pub color: [f32; 4],
    pub grid: GridSnapshot,
    pub text_color: [u8; 3],
}

pub struct RenderContext {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: PhysicalSize<u32>,
    pub scale_factor: f32,
    pub pane_pipeline: PanePipeline,
    pub text_stage: TextStage,
}

impl RenderContext {
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });

        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| anyhow!("no suitable GPU adapter found"))?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("wterm device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: caps.present_modes[0],
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let pane_pipeline = PanePipeline::new(&device, config.format);
        let mut text_stage = TextStage::new(&device, &queue, config.format);
        let scale_factor = window.scale_factor() as f32;
        text_stage.set_scale_factor(scale_factor);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            size,
            scale_factor,
            pane_pipeline,
            text_stage,
        })
    }

    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        self.scale_factor = scale_factor;
        self.text_stage.set_scale_factor(scale_factor);
    }

    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.size = new_size;
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn render(
        &mut self,
        panes: &[Rect],
        text_rects: &[Rect],
        grids: &[Option<GridSnapshot>],
        focused: Option<usize>,
        theme: Theme,
        cursor: Option<(Rect, [f32; 4])>,
        overlays: &[Overlay],
        spotlight: Option<&Spotlight>,
        selection: &[Rect],
    ) -> Result<(), wgpu::SurfaceError> {
        self.pane_pipeline.update_uniforms(
            &self.queue,
            [self.size.width as f32, self.size.height as f32],
        );
        self.pane_pipeline.update_instances(
            &self.device,
            &self.queue,
            panes,
            focused,
            theme.pane,
            theme.pane_focused,
        );

        let has_text = !grids.is_empty() || !overlays.is_empty();
        if has_text {
            self.text_stage.prepare(
                &self.device,
                &self.queue,
                (self.size.width, self.size.height),
                text_rects,
                grids,
                theme.text_fg,
                overlays,
            );
        }

        if let Some((rect, color)) = cursor {
            self.pane_pipeline.update_cursor(&self.queue, rect, color);
        }

        if !selection.is_empty() {
            self.pane_pipeline.update_selection(
                &self.device,
                &self.queue,
                selection,
                SELECTION_COLOR,
            );
        }

        if let Some(sp) = spotlight {
            let full = Rect::new(0.0, 0.0, self.size.width as f32, self.size.height as f32);
            self.pane_pipeline
                .update_backdrop(&self.queue, full, [0.0, 0.0, 0.0, 0.5]);
            self.pane_pipeline
                .update_spotlight(&self.queue, sp.rect, sp.color);
            let border_t = (2.0 * self.scale_factor).max(1.0);
            self.pane_pipeline
                .update_border(&self.queue, sp.rect, border_t, SPOTLIGHT_BORDER_COLOR);
            self.text_stage.prepare_spotlight(
                &self.device,
                &self.queue,
                sp.rect,
                &sp.grid,
                sp.text_color,
            );
        }

        let frame = self.surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wterm encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(theme.wgpu_clear()),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.pane_pipeline.draw(&mut pass, panes.len() as u32);
            self.pane_pipeline
                .draw_selection(&mut pass, selection.len() as u32);
            if has_text {
                self.text_stage.render(&mut pass);
            }
            if spotlight.is_some() {
                self.pane_pipeline.draw_backdrop(&mut pass);
                self.pane_pipeline.draw_spotlight(&mut pass);
                self.text_stage.render_spotlight(&mut pass);
                self.pane_pipeline.draw_border(&mut pass);
            }
            if cursor.is_some() {
                self.pane_pipeline.draw_cursor(&mut pass);
            }
        }

        self.queue.submit(Some(encoder.finish()));
        frame.present();

        if has_text {
            self.text_stage.trim();
        }
        Ok(())
    }
}
