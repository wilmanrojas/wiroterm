use glyphon::{
    Attrs, Buffer, Cache, Color as GlyphonColor, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport,
};

use crate::layout::geometry::Rect;
use crate::terminal::grid::{Color, GridSnapshot};

pub const FONT_SIZE: f32 = 13.0;
pub const LINE_HEIGHT: f32 = 16.0;
pub const CHAR_WIDTH: f32 = 7.8;
pub const TEXT_PADDING: f32 = 8.0;
pub const OVERLAY_FONT_SIZE: f32 = 12.0;
pub const OVERLAY_LINE_HEIGHT: f32 = 14.0;
/// Franja superior reservada en cada panel para la etiqueta (título). Lógica.
pub const HEADER_HEIGHT: f32 = 20.0;

pub struct Overlay {
    pub rect: Rect,
    pub text: String,
    pub color: [u8; 3],
}

pub struct TextStage {
    font_system: FontSystem,
    swash_cache: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    renderer: TextRenderer,
    spotlight_renderer: TextRenderer,
    buffers: Vec<Buffer>,
    overlay_buffers: Vec<Buffer>,
    spotlight_buffer: Buffer,
    cached_versions: Vec<u64>,
    cached_sizes: Vec<(f32, f32)>,
    cached_default_color: [u8; 3],
    line_height: f32,
    font_size: f32,
    scale_factor: f32,
}

impl TextStage {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let mut font_system = FontSystem::new();
        let swash_cache = SwashCache::new();
        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let mut atlas = TextAtlas::new(device, queue, &cache, format);
        let renderer =
            TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
        let spotlight_renderer =
            TextRenderer::new(&mut atlas, device, wgpu::MultisampleState::default(), None);
        let spotlight_buffer =
            Buffer::new(&mut font_system, Metrics::new(FONT_SIZE, LINE_HEIGHT));
        Self {
            font_system,
            swash_cache,
            viewport,
            atlas,
            renderer,
            spotlight_renderer,
            buffers: Vec::new(),
            overlay_buffers: Vec::new(),
            spotlight_buffer,
            cached_versions: Vec::new(),
            cached_sizes: Vec::new(),
            cached_default_color: [0, 0, 0],
            line_height: LINE_HEIGHT,
            font_size: FONT_SIZE,
            scale_factor: 1.0,
        }
    }

    /// Reescala las métricas de fuente al factor DPI de la pantalla actual.
    /// En Retina (scale_factor ≈ 2.0) duplica el tamaño en píxeles físicos
    /// para que el texto se vea igual que en una pantalla 1x.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.scale_factor = scale_factor;
        self.font_size = FONT_SIZE * scale_factor;
        self.line_height = LINE_HEIGHT * scale_factor;

        let metrics = Metrics::new(self.font_size, self.line_height);
        for buf in &mut self.buffers {
            buf.set_metrics(&mut self.font_system, metrics);
        }
        self.spotlight_buffer
            .set_metrics(&mut self.font_system, metrics);
        let overlay_metrics = Metrics::new(
            OVERLAY_FONT_SIZE * scale_factor,
            OVERLAY_LINE_HEIGHT * scale_factor,
        );
        for buf in &mut self.overlay_buffers {
            buf.set_metrics(&mut self.font_system, overlay_metrics);
        }
        for v in &mut self.cached_versions {
            *v = u64::MAX;
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_size: (u32, u32),
        rects: &[Rect],
        grids: &[Option<GridSnapshot>],
        default_color: [u8; 3],
        overlays: &[Overlay],
    ) {
        self.viewport.update(
            queue,
            Resolution {
                width: screen_size.0,
                height: screen_size.1,
            },
        );

        if self.cached_default_color != default_color {
            for v in &mut self.cached_versions {
                *v = u64::MAX;
            }
            self.cached_default_color = default_color;
        }

        let count = rects.len().min(grids.len());
        while self.buffers.len() < count {
            self.buffers.push(Buffer::new(
                &mut self.font_system,
                Metrics::new(self.font_size, self.line_height),
            ));
            self.cached_versions.push(u64::MAX);
            self.cached_sizes.push((0.0, 0.0));
        }
        self.buffers.truncate(count);
        self.cached_versions.truncate(count);
        self.cached_sizes.truncate(count);

        let default_glyphon_color =
            GlyphonColor::rgb(default_color[0], default_color[1], default_color[2]);

        let padding = TEXT_PADDING * self.scale_factor;
        let default_attrs = Attrs::new().family(Family::Monospace);

        for i in 0..count {
            let rect = rects[i];
            let inner_w = (rect.w - 2.0 * padding).max(1.0);
            let inner_h = (rect.h - 2.0 * padding).max(1.0);

            let Some(grid) = &grids[i] else { continue };

            let size_changed = (self.cached_sizes[i].0 - inner_w).abs() > 0.5
                || (self.cached_sizes[i].1 - inner_h).abs() > 0.5;
            let version_changed = self.cached_versions[i] != grid.version;

            if !size_changed && !version_changed {
                continue;
            }

            let buf = &mut self.buffers[i];
            buf.set_size(&mut self.font_system, Some(inner_w), Some(inner_h));

            let parts = build_spans(grid, default_glyphon_color);
            if parts.is_empty() {
                buf.set_text(&mut self.font_system, "", default_attrs, Shaping::Advanced);
            } else {
                let spans = parts
                    .iter()
                    .map(|(s, c)| (s.as_str(), default_attrs.color(*c)));
                buf.set_rich_text(&mut self.font_system, spans, default_attrs, Shaping::Advanced);
            }
            buf.shape_until_scroll(&mut self.font_system, false);

            let total = buf.layout_runs().count();
            let visible = (inner_h / self.line_height) as usize;
            if total > visible {
                let mut scroll = buf.scroll();
                scroll.line = total - visible;
                buf.set_scroll(scroll);
            }

            self.cached_versions[i] = grid.version;
            self.cached_sizes[i] = (inner_w, inner_h);
        }

        // Overlay buffers: re-shaped every frame (cheap, short text).
        while self.overlay_buffers.len() < overlays.len() {
            self.overlay_buffers.push(Buffer::new(
                &mut self.font_system,
                Metrics::new(
                    OVERLAY_FONT_SIZE * self.scale_factor,
                    OVERLAY_LINE_HEIGHT * self.scale_factor,
                ),
            ));
        }
        self.overlay_buffers.truncate(overlays.len());

        let overlay_attrs = Attrs::new().family(Family::Monospace);
        for (i, ov) in overlays.iter().enumerate() {
            let buf = &mut self.overlay_buffers[i];
            buf.set_size(&mut self.font_system, Some(ov.rect.w), Some(ov.rect.h));
            buf.set_text(&mut self.font_system, &ov.text, overlay_attrs, Shaping::Advanced);
            buf.shape_until_scroll(&mut self.font_system, false);
        }

        let mut areas: Vec<TextArea> = (0..count)
            .map(|i| {
                let rect = rects[i];
                TextArea {
                    buffer: &self.buffers[i],
                    left: rect.x + padding,
                    top: rect.y + padding,
                    scale: 1.0,
                    bounds: TextBounds {
                        left: rect.x as i32,
                        top: rect.y as i32,
                        right: (rect.x + rect.w) as i32,
                        bottom: (rect.y + rect.h) as i32,
                    },
                    default_color: default_glyphon_color,
                    custom_glyphs: &[],
                }
            })
            .collect();

        for (i, ov) in overlays.iter().enumerate() {
            let color = GlyphonColor::rgb(ov.color[0], ov.color[1], ov.color[2]);
            areas.push(TextArea {
                buffer: &self.overlay_buffers[i],
                left: ov.rect.x,
                top: ov.rect.y,
                scale: 1.0,
                bounds: TextBounds {
                    left: ov.rect.x as i32,
                    top: ov.rect.y as i32,
                    right: (ov.rect.x + ov.rect.w) as i32,
                    bottom: (ov.rect.y + ov.rect.h) as i32,
                },
                default_color: color,
                custom_glyphs: &[],
            });
        }

        if let Err(e) = self.renderer.prepare(
            device,
            queue,
            &mut self.font_system,
            &mut self.atlas,
            &mut self.viewport,
            areas,
            &mut self.swash_cache,
        ) {
            log::warn!("text prepare error: {e}");
        }
    }

    pub fn render<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if let Err(e) = self.renderer.render(&self.atlas, &self.viewport, pass) {
            log::warn!("text render error: {e}");
        }
    }

    pub fn prepare_spotlight(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rect: Rect,
        grid: &GridSnapshot,
        default_color: [u8; 3],
    ) {
        let padding = TEXT_PADDING * self.scale_factor;
        let inner_w = (rect.w - 2.0 * padding).max(1.0);
        let inner_h = (rect.h - 2.0 * padding).max(1.0);

        let default_glyphon_color =
            GlyphonColor::rgb(default_color[0], default_color[1], default_color[2]);
        let default_attrs = Attrs::new().family(Family::Monospace);

        self.spotlight_buffer
            .set_size(&mut self.font_system, Some(inner_w), Some(inner_h));
        let parts = build_spans(grid, default_glyphon_color);
        if parts.is_empty() {
            self.spotlight_buffer.set_text(
                &mut self.font_system,
                "",
                default_attrs,
                Shaping::Advanced,
            );
        } else {
            let spans = parts
                .iter()
                .map(|(s, c)| (s.as_str(), default_attrs.color(*c)));
            self.spotlight_buffer.set_rich_text(
                &mut self.font_system,
                spans,
                default_attrs,
                Shaping::Advanced,
            );
        }
        self.spotlight_buffer
            .shape_until_scroll(&mut self.font_system, false);

        let total = self.spotlight_buffer.layout_runs().count();
        let visible = (inner_h / self.line_height) as usize;
        if total > visible {
            let mut scroll = self.spotlight_buffer.scroll();
            scroll.line = total - visible;
            self.spotlight_buffer.set_scroll(scroll);
        }

        let area = TextArea {
            buffer: &self.spotlight_buffer,
            left: rect.x + padding,
            top: rect.y + padding,
            scale: 1.0,
            bounds: TextBounds {
                left: rect.x as i32,
                top: rect.y as i32,
                right: (rect.x + rect.w) as i32,
                bottom: (rect.y + rect.h) as i32,
            },
            default_color: default_glyphon_color,
            custom_glyphs: &[],
        };

        if let Err(e) = self.spotlight_renderer.prepare(
            device,
            queue,
            &mut self.font_system,
            &mut self.atlas,
            &mut self.viewport,
            [area],
            &mut self.swash_cache,
        ) {
            log::warn!("spotlight prepare error: {e}");
        }
    }

    pub fn render_spotlight<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if let Err(e) = self
            .spotlight_renderer
            .render(&self.atlas, &self.viewport, pass)
        {
            log::warn!("spotlight render error: {e}");
        }
    }

    pub fn trim(&mut self) {
        self.atlas.trim();
    }
}

fn build_spans(grid: &GridSnapshot, default_color: GlyphonColor) -> Vec<(String, GlyphonColor)> {
    let mut out: Vec<(String, GlyphonColor)> = Vec::new();
    for r in 0..grid.rows {
        let mut current_text = String::new();
        let mut current_color = default_color;
        let mut first_in_row = true;

        for c in 0..grid.cols {
            let cell = grid.cells[r * grid.cols + c];
            let cell_color = match cell.fg {
                Color::Default => default_color,
                _ => {
                    let (cr, cg, cb) = cell.fg.to_rgb(true);
                    GlyphonColor::rgb(cr, cg, cb)
                }
            };

            if first_in_row {
                current_color = cell_color;
                first_in_row = false;
            } else if cell_color != current_color {
                out.push((std::mem::take(&mut current_text), current_color));
                current_color = cell_color;
            }
            current_text.push(cell.ch);
        }
        if !current_text.is_empty() {
            out.push((current_text, current_color));
        }
        if r + 1 < grid.rows {
            out.push(("\n".to_string(), default_color));
        }
    }
    out
}
