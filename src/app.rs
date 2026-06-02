use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::config::settings::{Theme, SCROLLBACK_LIMIT, THEMES};
use crate::layout::geometry::Rect;
use crate::layout::radial::{compute, RadialConfig, RadialLayout};
use crate::render::context::{RenderContext, Spotlight};
use crate::render::text::{Overlay, CHAR_WIDTH, LINE_HEIGHT, OVERLAY_LINE_HEIGHT, TEXT_PADDING};
use crate::terminal::grid::GridSnapshot;
use crate::terminal::session::Session;

pub struct App {
    window: Option<Arc<Window>>,
    ctx: Option<RenderContext>,
    layout_cfg: RadialConfig,
    pane_count: usize,
    modifiers: ModifiersState,
    sessions: Vec<Session>,
    session_sizes: Vec<(u16, u16)>,
    focused: usize,
    theme_index: usize,
    zoomed: bool,
    focus_mode: bool,
    command_mode: bool,
    command_buffer: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            window: None,
            ctx: None,
            layout_cfg: RadialConfig::default(),
            pane_count: 1,
            modifiers: ModifiersState::empty(),
            sessions: Vec::new(),
            session_sizes: Vec::new(),
            focused: 0,
            theme_index: 0,
            zoomed: false,
            focus_mode: false,
            command_mode: false,
            command_buffer: String::new(),
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    fn current_layout(&self) -> Option<RadialLayout> {
        let ctx = self.ctx.as_ref()?;
        let area = Rect::new(0.0, 0.0, ctx.size.width as f32, ctx.size.height as f32);
        if self.zoomed && !self.sessions.is_empty() {
            let inner = area.shrink(self.layout_cfg.margin);
            Some(RadialLayout {
                rects: vec![inner],
                center_index: 0,
            })
        } else {
            Some(compute(area, self.pane_count, &self.layout_cfg))
        }
    }

    fn update_title(&self) {
        if let Some(window) = self.window.as_ref() {
            let name = self.theme().name;
            let title = if self.zoomed {
                format!("wterm — {} [ZOOM]", name)
            } else {
                format!("wterm — {}", name)
            };
            window.set_title(&title);
        }
    }

    fn toggle_zoom(&mut self) {
        self.zoomed = !self.zoomed;
        if self.zoomed {
            self.focus_mode = false;
        }
        log::info!("zoom -> {}", self.zoomed);
        self.update_title();
    }

    fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        if self.focus_mode {
            self.zoomed = false;
        }
        log::info!("focus_mode -> {}", self.focus_mode);
    }

    fn add_pane(&mut self) {
        match Session::spawn(24, 80, self.theme(), SCROLLBACK_LIMIT) {
            Ok(s) => {
                self.sessions.push(s);
                self.session_sizes.push((0, 0));
            }
            Err(e) => log::error!("failed to spawn session: {e}"),
        }
        self.pane_count += 1;
        log::info!(
            "pane_count -> {} (sessions: {})",
            self.pane_count,
            self.sessions.len()
        );
    }

    fn cycle_focus(&mut self) {
        if !self.sessions.is_empty() {
            self.focused = (self.focused + 1) % self.sessions.len();
            log::info!("focused -> {}", self.focused);
        }
    }

    fn theme(&self) -> Theme {
        THEMES[self.theme_index % THEMES.len()]
    }

    fn resize_sessions_to(&mut self, layout: &RadialLayout) {
        while self.session_sizes.len() < self.sessions.len() {
            self.session_sizes.push((0, 0));
        }
        if self.zoomed {
            let Some(pane) = layout.rects.first() else { return };
            if self.sessions.get(self.focused).is_none() {
                return;
            }
            let cols = ((pane.w - 2.0 * TEXT_PADDING) / CHAR_WIDTH).floor().max(1.0) as u16;
            let rows = ((pane.h - 2.0 * TEXT_PADDING) / LINE_HEIGHT).floor().max(1.0) as u16;
            if self.session_sizes[self.focused] != (rows, cols) {
                if let Err(e) = self.sessions[self.focused].resize(rows, cols) {
                    log::warn!("resize zoomed session: {e}");
                } else {
                    self.session_sizes[self.focused] = (rows, cols);
                }
            }
            return;
        }
        // Si focus_mode está activo, la sesión enfocada se redimensiona al rect del spotlight.
        let spotlight_rect: Option<Rect> = if self.focus_mode {
            self.ctx.as_ref().map(|c| {
                let win_w = c.size.width as f32;
                let win_h = c.size.height as f32;
                let sp_w = win_w * 0.6;
                let sp_h = win_h * 0.75;
                Rect::new((win_w - sp_w) / 2.0, (win_h - sp_h) / 2.0, sp_w, sp_h)
            })
        } else {
            None
        };
        let focused = self.focused;
        let n = self.sessions.len().min(layout.rects.len());
        for i in 0..n {
            let rect = if i == focused {
                spotlight_rect.unwrap_or(layout.rects[i])
            } else {
                layout.rects[i]
            };
            let cols = ((rect.w - 2.0 * TEXT_PADDING) / CHAR_WIDTH).floor().max(1.0) as u16;
            let rows = ((rect.h - 2.0 * TEXT_PADDING) / LINE_HEIGHT).floor().max(1.0) as u16;
            if self.session_sizes[i] != (rows, cols) {
                if let Err(e) = self.sessions[i].resize(rows, cols) {
                    log::warn!("resize session {i} failed: {e}");
                } else {
                    self.session_sizes[i] = (rows, cols);
                }
            }
        }
    }

    fn cycle_theme(&mut self) {
        self.theme_index = (self.theme_index + 1) % THEMES.len();
        log::info!("theme -> {}", self.theme().name);
        self.update_title();
    }

    fn handle_key(&mut self, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }

        if self.command_mode {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.command_mode = false;
                    self.command_buffer.clear();
                }
                Key::Named(NamedKey::Enter) => {
                    if let Ok(n) = self.command_buffer.parse::<usize>() {
                        if n >= 1 && n <= self.sessions.len() {
                            self.focused = n - 1;
                            log::info!("focused -> {}", self.focused);
                        }
                    }
                    self.command_mode = false;
                    self.command_buffer.clear();
                }
                Key::Named(NamedKey::Backspace) => {
                    self.command_buffer.pop();
                }
                Key::Character(s) => {
                    for c in s.chars() {
                        if c.is_ascii_digit() {
                            self.command_buffer.push(c);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if self.modifiers.control_key() {
            if event.logical_key == Key::Named(NamedKey::Tab) {
                self.cycle_focus();
                return;
            }

            if self.modifiers.shift_key()
                && event.physical_key == PhysicalKey::Code(KeyCode::KeyZ)
            {
                self.toggle_zoom();
                return;
            }

            let is_plus = matches!(
                &event.logical_key,
                Key::Character(s) if matches!(s.as_str(), "+" | "=")
            ) || event.physical_key == PhysicalKey::Code(KeyCode::NumpadAdd);
            if is_plus {
                self.add_pane();
                return;
            }

            if matches!(&event.logical_key, Key::Character(s) if s.as_str() == ";") {
                self.cycle_theme();
                return;
            }

            if matches!(&event.logical_key, Key::Character(s) if s.eq_ignore_ascii_case("p")) {
                self.command_mode = true;
                self.command_buffer.clear();
                log::info!("command mode");
                return;
            }

            if matches!(&event.logical_key, Key::Character(s) if s.eq_ignore_ascii_case("f")) {
                self.toggle_focus_mode();
                return;
            }

            if event.physical_key == PhysicalKey::Code(KeyCode::PageUp) {
                if let Some(s) = self.sessions.get(self.focused) {
                    s.scroll_view_up_page();
                }
                return;
            }
            if event.physical_key == PhysicalKey::Code(KeyCode::PageDown) {
                if let Some(s) = self.sessions.get(self.focused) {
                    s.scroll_view_down_page();
                }
                return;
            }

            if let Key::Character(s) = &event.logical_key {
                if let Some(c) = s.chars().next() {
                    if c.is_ascii_alphabetic() {
                        let ctrl_byte = c.to_ascii_uppercase() as u8 - b'A' + 1;
                        if let Some(session) = self.sessions.get_mut(self.focused) {
                            let _ = session.write_input(&[ctrl_byte]);
                        }
                        return;
                    }
                }
            }
        }

        let Some(session) = self.sessions.get_mut(self.focused) else {
            return;
        };
        if let Some(text) = &event.text {
            let _ = session.write_input(text.as_bytes());
        } else if let Key::Named(named) = event.logical_key {
            if let Some(bytes) = named_key_bytes(named) {
                let _ = session.write_input(bytes);
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(format!("wterm — {}", self.theme().name))
            .with_inner_size(LogicalSize::new(1400.0, 900.0));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let ctx = pollster::block_on(RenderContext::new(window.clone()))
            .expect("failed to initialize render context");
        match Session::spawn(24, 80, self.theme(), SCROLLBACK_LIMIT) {
            Ok(s) => {
                self.sessions.push(s);
                self.session_sizes.push((0, 0));
            }
            Err(e) => log::error!("failed to spawn first session: {e}"),
        }
        window.request_redraw();
        self.window = Some(window);
        self.ctx = Some(ctx);
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(ctx) = self.ctx.as_mut() {
                    ctx.resize(size);
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_key(event);
            }
            WindowEvent::RedrawRequested => {
                let layout = self.current_layout();
                let theme = self.theme();
                if let Some(layout) = layout.as_ref() {
                    self.resize_sessions_to(layout);
                }
                let zoomed = self.zoomed;
                let grids: Vec<Option<GridSnapshot>> = if zoomed {
                    vec![self.sessions.get(self.focused).and_then(|s| s.snapshot_grid())]
                } else {
                    self.sessions.iter().map(|s| s.snapshot_grid()).collect()
                };
                if let (Some(ctx), Some(layout)) = (self.ctx.as_mut(), layout) {
                    let grids: Vec<Option<GridSnapshot>> = (0..layout.rects.len())
                        .map(|i| grids.get(i).cloned().flatten())
                        .collect();
                    let visible_focused = if zoomed {
                        Some(0)
                    } else if self.focused < layout.rects.len() {
                        Some(self.focused)
                    } else {
                        None
                    };
                    let highlight = if zoomed { None } else { visible_focused };
                    let cursor = visible_focused.and_then(|f| {
                        let pane = layout.rects.get(f)?;
                        let snap = grids.get(f)?.as_ref()?;
                        if snap.cursor_row >= snap.rows {
                            return None;
                        }
                        let inner_h = (pane.h - 2.0 * TEXT_PADDING).max(1.0);
                        let visible_lines = (inner_h / LINE_HEIGHT) as usize;
                        let scroll = snap.rows.saturating_sub(visible_lines);
                        if snap.cursor_row < scroll {
                            return None;
                        }
                        let screen_row = snap.cursor_row - scroll;
                        let cursor_x =
                            pane.x + TEXT_PADDING + snap.cursor_col as f32 * CHAR_WIDTH;
                        let cursor_y = pane.y + TEXT_PADDING + screen_row as f32 * LINE_HEIGHT;
                        let rect = Rect::new(cursor_x, cursor_y, CHAR_WIDTH, LINE_HEIGHT);
                        let [r, g, b] = theme.text_fg;
                        Some((
                            rect,
                            [
                                r as f32 / 255.0,
                                g as f32 / 255.0,
                                b as f32 / 255.0,
                                0.55,
                            ],
                        ))
                    });
                    let render_theme = if zoomed {
                        let mut t = theme;
                        t.pane = theme.background;
                        t.pane_focused = theme.background;
                        t
                    } else {
                        theme
                    };

                    let mut overlays: Vec<Overlay> = Vec::new();
                    if !zoomed {
                        for (i, rect) in layout.rects.iter().enumerate() {
                            let badge_w = 20.0;
                            let badge_h = OVERLAY_LINE_HEIGHT;
                            let badge_x = rect.x + rect.w - badge_w - 4.0;
                            let badge_y = rect.y + 2.0;
                            overlays.push(Overlay {
                                rect: Rect::new(badge_x, badge_y, badge_w, badge_h),
                                text: format!("{}", i + 1),
                                color: theme.dir_color,
                            });
                        }
                    }
                    if self.command_mode {
                        let cmd_w = 220.0;
                        let cmd_h = OVERLAY_LINE_HEIGHT + 4.0;
                        let cmd_x = (ctx.size.width as f32 - cmd_w) / 2.0;
                        let cmd_y = 4.0;
                        overlays.push(Overlay {
                            rect: Rect::new(cmd_x, cmd_y, cmd_w, cmd_h),
                            text: format!("focus pane: {}_", self.command_buffer),
                            color: theme.executable_color,
                        });
                    }

                    // Spotlight: panel enfocado centrado al 60% × 75% con transparencia.
                    let mut spotlight: Option<Spotlight> = None;
                    let mut spotlight_cursor: Option<(Rect, [f32; 4])> = None;
                    if self.focus_mode && !zoomed {
                        if let Some(snap) =
                            self.sessions.get(self.focused).and_then(|s| s.snapshot_grid())
                        {
                            let win_w = ctx.size.width as f32;
                            let win_h = ctx.size.height as f32;
                            let sp_w = win_w * 0.6;
                            let sp_h = win_h * 0.75;
                            let sp_x = (win_w - sp_w) / 2.0;
                            let sp_y = (win_h - sp_h) / 2.0;
                            let sp_rect = Rect::new(sp_x, sp_y, sp_w, sp_h);
                            let color = [
                                theme.pane_focused[0],
                                theme.pane_focused[1],
                                theme.pane_focused[2],
                                0.92,
                            ];

                            // Cursor del spotlight
                            if snap.cursor_row < snap.rows {
                                let inner_h = (sp_h - 2.0 * TEXT_PADDING).max(1.0);
                                let visible_lines = (inner_h / LINE_HEIGHT) as usize;
                                let scroll = snap.rows.saturating_sub(visible_lines);
                                if snap.cursor_row >= scroll {
                                    let screen_row = snap.cursor_row - scroll;
                                    let cx =
                                        sp_x + TEXT_PADDING + snap.cursor_col as f32 * CHAR_WIDTH;
                                    let cy = sp_y + TEXT_PADDING + screen_row as f32 * LINE_HEIGHT;
                                    let cr = Rect::new(cx, cy, CHAR_WIDTH, LINE_HEIGHT);
                                    let [r, g, b] = theme.text_fg;
                                    spotlight_cursor = Some((
                                        cr,
                                        [
                                            r as f32 / 255.0,
                                            g as f32 / 255.0,
                                            b as f32 / 255.0,
                                            0.55,
                                        ],
                                    ));
                                }
                            }

                            spotlight = Some(Spotlight {
                                rect: sp_rect,
                                color,
                                grid: snap,
                                text_color: theme.text_fg,
                            });
                        }
                    }

                    let final_cursor = if spotlight.is_some() {
                        spotlight_cursor
                    } else {
                        cursor
                    };

                    match ctx.render(
                        &layout.rects,
                        &grids,
                        highlight,
                        render_theme,
                        final_cursor,
                        &overlays,
                        spotlight.as_ref(),
                    ) {
                        Ok(()) => {}
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            let size = ctx.size;
                            ctx.resize(size);
                        }
                        Err(e) => log::error!("render error: {e}"),
                    }
                }
            }
            _ => {}
        }
    }
}

fn named_key_bytes(k: NamedKey) -> Option<&'static [u8]> {
    use NamedKey::*;
    Some(match k {
        Enter => b"\r",
        Backspace => b"\x7f",
        Tab => b"\t",
        Escape => b"\x1b",
        ArrowLeft => b"\x1b[D",
        ArrowRight => b"\x1b[C",
        ArrowUp => b"\x1b[A",
        ArrowDown => b"\x1b[B",
        Delete => b"\x1b[3~",
        Home => b"\x1b[H",
        End => b"\x1b[F",
        PageUp => b"\x1b[5~",
        PageDown => b"\x1b[6~",
        Space => b" ",
        _ => return None,
    })
}
