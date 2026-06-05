use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::config::settings::{Theme, SCROLLBACK_LIMIT, THEMES};
use crate::layout::geometry::Rect;
use crate::layout::radial::{compute, RadialConfig, RadialLayout};
use crate::render::context::{RenderContext, Spotlight};
use crate::render::text::{
    Overlay, CHAR_WIDTH, HEADER_HEIGHT, LINE_HEIGHT, OVERLAY_LINE_HEIGHT, TEXT_PADDING,
};
use crate::terminal::grid::GridSnapshot;
use crate::terminal::session::Session;

/// Selección de texto activa, anclada a un panel. Coordenadas en (fila, columna)
/// de la grilla visible.
#[derive(Clone, Copy)]
struct Selection {
    pane: usize,
    anchor: (usize, usize),
    head: (usize, usize),
}

impl Selection {
    /// Devuelve (inicio, fin) ordenados por posición lineal (fila, luego columna).
    fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

pub struct App {
    window: Option<Arc<Window>>,
    ctx: Option<RenderContext>,
    layout_cfg: RadialConfig,
    pane_count: usize,
    modifiers: ModifiersState,
    sessions: Vec<Session>,
    session_sizes: Vec<(u16, u16)>,
    labels: Vec<String>,
    focused: usize,
    theme_index: usize,
    zoomed: bool,
    focus_mode: bool,
    command_mode: bool,
    command_buffer: String,
    label_mode: bool,
    label_buffer: String,
    scale_factor: f32,
    selection: Option<Selection>,
    selecting: bool,
    cursor_pos: (f64, f64),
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
            labels: Vec::new(),
            focused: 0,
            theme_index: 0,
            zoomed: false,
            focus_mode: false,
            command_mode: false,
            command_buffer: String::new(),
            label_mode: false,
            label_buffer: String::new(),
            scale_factor: 1.0,
            selection: None,
            selecting: false,
            cursor_pos: (0.0, 0.0),
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    // Métricas en píxeles físicos: las constantes son lógicas y se escalan por
    // el factor DPI de la pantalla (Retina ≈ 2.0) para que el grid y el cursor
    // coincidan con el texto renderizado por TextStage.
    fn char_w(&self) -> f32 {
        CHAR_WIDTH * self.scale_factor
    }

    fn line_h(&self) -> f32 {
        LINE_HEIGHT * self.scale_factor
    }

    fn pad(&self) -> f32 {
        TEXT_PADDING * self.scale_factor
    }

    // Rect del área de terminal de un panel: el rect completo menos la franja
    // superior reservada para el título.
    fn content_rect(&self, pane: Rect) -> Rect {
        let h = HEADER_HEIGHT * self.scale_factor;
        Rect::new(pane.x, pane.y + h, pane.w, (pane.h - h).max(1.0))
    }

    /// Mapea una posición física del puntero a (sesión, fila, columna) de la
    /// grilla visible del panel bajo el cursor.
    fn hit_test(&self, x: f32, y: f32) -> Option<(usize, usize, usize)> {
        let layout = self.current_layout()?;
        for (li, rect) in layout.rects.iter().enumerate() {
            if x < rect.x || x > rect.x + rect.w || y < rect.y || y > rect.y + rect.h {
                continue;
            }
            let session = if self.zoomed { self.focused } else { li };
            let (rows, cols) = self.session_sizes.get(session).copied().unwrap_or((0, 0));
            if rows == 0 || cols == 0 {
                return None;
            }
            let content = self.content_rect(*rect);
            let rel_x = (x - content.x - self.pad()).max(0.0);
            let rel_y = (y - content.y - self.pad()).max(0.0);
            let col = ((rel_x / self.char_w()) as usize).min(cols as usize - 1);
            let row = ((rel_y / self.line_h()) as usize).min(rows as usize - 1);
            return Some((session, row, col));
        }
        None
    }

    /// Rects (en píxeles físicos) del resaltado de la selección activa, uno por fila.
    fn selection_rects(&self, layout: &RadialLayout) -> Vec<Rect> {
        let Some(sel) = self.selection else {
            return Vec::new();
        };
        if sel.is_empty() {
            return Vec::new();
        }
        let rect = if self.zoomed {
            if sel.pane == self.focused {
                layout.rects.first().copied()
            } else {
                None
            }
        } else {
            layout.rects.get(sel.pane).copied()
        };
        let Some(rect) = rect else {
            return Vec::new();
        };
        let (rows, cols) = self.session_sizes.get(sel.pane).copied().unwrap_or((0, 0));
        if rows == 0 || cols == 0 {
            return Vec::new();
        }
        let content = self.content_rect(rect);
        let (char_w, line_h, pad) = (self.char_w(), self.line_h(), self.pad());
        let (start, end) = sel.ordered();
        let mut rects = Vec::new();
        for r in start.0..=end.0.min(rows as usize - 1) {
            let c0 = if r == start.0 { start.1 } else { 0 };
            let c1 = if r == end.0 { end.1 } else { cols as usize - 1 };
            let c1 = c1.min(cols as usize - 1);
            if c1 < c0 {
                continue;
            }
            let x = content.x + pad + c0 as f32 * char_w;
            let w = (c1 - c0 + 1) as f32 * char_w;
            let y = content.y + pad + r as f32 * line_h;
            rects.push(Rect::new(x, y, w, line_h));
        }
        rects
    }

    fn copy_selection(&self) {
        let Some(sel) = self.selection else { return };
        if sel.is_empty() {
            return;
        }
        let Some(snap) = self.sessions.get(sel.pane).and_then(|s| s.snapshot_grid()) else {
            return;
        };
        let text = extract_selection(&snap, &sel);
        if text.is_empty() {
            return;
        }
        match arboard::Clipboard::new() {
            Ok(mut cb) => {
                if let Err(e) = cb.set_text(text) {
                    log::warn!("clipboard set: {e}");
                }
            }
            Err(e) => log::warn!("clipboard open: {e}"),
        }
    }

    fn paste(&mut self) {
        let text = match arboard::Clipboard::new().and_then(|mut cb| cb.get_text()) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("clipboard get: {e}");
                return;
            }
        };
        if text.is_empty() {
            return;
        }
        // Los saltos de línea se envían como CR, igual que pulsar Enter.
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        if let Some(session) = self.sessions.get_mut(self.focused) {
            let _ = session.write_input(normalized.as_bytes());
        }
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
                self.labels.push(String::new());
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
            let c = self.content_rect(*pane);
            let cols = ((c.w - 2.0 * self.pad()) / self.char_w()).floor().max(1.0) as u16;
            let rows = ((c.h - 2.0 * self.pad()) / self.line_h()).floor().max(1.0) as u16;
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
            // El panel enfocado en focus_mode usa el rect completo del spotlight
            // (sin header); el resto reserva la franja de título.
            let rect = if i == focused && spotlight_rect.is_some() {
                spotlight_rect.unwrap()
            } else {
                self.content_rect(layout.rects[i])
            };
            let cols = ((rect.w - 2.0 * self.pad()) / self.char_w()).floor().max(1.0) as u16;
            let rows = ((rect.h - 2.0 * self.pad()) / self.line_h()).floor().max(1.0) as u16;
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

        if self.label_mode {
            let key = &event.logical_key;
            // Enter puede llegar como tecla nombrada o como texto "\r"/"\n"
            // según la plataforma; aceptamos ambos para confirmar.
            let is_enter = matches!(key, Key::Named(NamedKey::Enter))
                || event
                    .text
                    .as_ref()
                    .is_some_and(|t| t.as_str() == "\r" || t.as_str() == "\n");
            if matches!(key, Key::Named(NamedKey::Escape)) {
                self.label_mode = false;
                self.label_buffer.clear();
            } else if is_enter {
                // Guarda la etiqueta y vuelve al terminal normal.
                let text = self.label_buffer.trim().to_string();
                if let Some(l) = self.labels.get_mut(self.focused) {
                    *l = text;
                }
                self.label_mode = false;
                self.label_buffer.clear();
            } else if matches!(key, Key::Named(NamedKey::Backspace)) {
                self.label_buffer.pop();
            } else if matches!(key, Key::Named(NamedKey::Space)) {
                self.label_buffer.push(' ');
            } else if let Key::Character(s) = key {
                for c in s.chars() {
                    if !c.is_control() {
                        self.label_buffer.push(c);
                    }
                }
            }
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

        // Copiar/pegar con la tecla Command (⌘) en macOS.
        if self.modifiers.super_key() {
            if let Key::Character(s) = &event.logical_key {
                match s.to_ascii_lowercase().as_str() {
                    "c" => {
                        self.copy_selection();
                        return;
                    }
                    "v" => {
                        self.paste();
                        return;
                    }
                    _ => {}
                }
            }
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

            if matches!(&event.logical_key, Key::Character(s) if s.eq_ignore_ascii_case("l")) {
                // Editar la etiqueta del panel enfocado; parte del valor actual.
                self.label_mode = true;
                self.label_buffer = self.labels.get(self.focused).cloned().unwrap_or_default();
                log::info!("label mode");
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
                        self.selection = None;
                        if let Some(session) = self.sessions.get_mut(self.focused) {
                            let _ = session.write_input(&[ctrl_byte]);
                        }
                        return;
                    }
                }
            }
        }

        // Cualquier escritura al PTY descarta la selección visible.
        self.selection = None;
        let Some(session) = self.sessions.get_mut(self.focused) else {
            return;
        };
        // Las teclas nombradas con secuencia de terminal conocida (Backspace,
        // flechas, Enter, Tab…) tienen prioridad sobre event.text, que en macOS
        // trae códigos de función PUA (U+F700…) que el shell no entiende.
        if let Key::Named(named) = event.logical_key {
            if let Some(bytes) = named_key_bytes(named) {
                let _ = session.write_input(bytes);
                return;
            }
        }
        if let Some(text) = &event.text {
            let _ = session.write_input(text.as_bytes());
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
        self.scale_factor = window.scale_factor() as f32;
        let ctx = pollster::block_on(RenderContext::new(window.clone()))
            .expect("failed to initialize render context");
        match Session::spawn(24, 80, self.theme(), SCROLLBACK_LIMIT) {
            Ok(s) => {
                self.sessions.push(s);
                self.session_sizes.push((0, 0));
                self.labels.push(String::new());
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
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                // Al mover la ventana entre la pantalla Retina y el monitor 4K
                // el factor DPI cambia; reescalamos fuente y métricas.
                self.scale_factor = scale_factor as f32;
                if let Some(ctx) = self.ctx.as_mut() {
                    ctx.set_scale_factor(scale_factor as f32);
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = (position.x, position.y);
                if self.selecting {
                    let (x, y) = (position.x as f32, position.y as f32);
                    if let Some((session, row, col)) = self.hit_test(x, y) {
                        if let Some(sel) = self.selection.as_mut() {
                            if sel.pane == session {
                                sel.head = (row, col);
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = (self.cursor_pos.0 as f32, self.cursor_pos.1 as f32);
                match state {
                    ElementState::Pressed => {
                        if let Some((session, row, col)) = self.hit_test(x, y) {
                            self.focused = session;
                            self.selection = Some(Selection {
                                pane: session,
                                anchor: (row, col),
                                head: (row, col),
                            });
                            self.selecting = true;
                        } else {
                            self.selection = None;
                            self.selecting = false;
                        }
                    }
                    ElementState::Released => {
                        self.selecting = false;
                        // Un clic sin arrastre no deja selección.
                        if let Some(sel) = self.selection {
                            if sel.is_empty() {
                                self.selection = None;
                            }
                        }
                    }
                }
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
                // Métricas físicas capturadas antes de tomar prestado self.ctx.
                let sf = self.scale_factor;
                let char_w = self.char_w();
                let line_h = self.line_h();
                let pad = self.pad();
                // Rects de contenido (sin la franja de título) donde se dibuja el grid.
                let text_rects: Vec<Rect> = layout
                    .as_ref()
                    .map(|l| l.rects.iter().map(|r| self.content_rect(*r)).collect())
                    .unwrap_or_default();
                // Rects del resaltado de selección (antes de prestar self.ctx).
                let selection_rects: Vec<Rect> = layout
                    .as_ref()
                    .map(|l| self.selection_rects(l))
                    .unwrap_or_default();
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
                        let pane = text_rects.get(f)?;
                        let snap = grids.get(f)?.as_ref()?;
                        if snap.cursor_row >= snap.rows {
                            return None;
                        }
                        let inner_h = (pane.h - 2.0 * pad).max(1.0);
                        let visible_lines = (inner_h / line_h) as usize;
                        let scroll = snap.rows.saturating_sub(visible_lines);
                        if snap.cursor_row < scroll {
                            return None;
                        }
                        let screen_row = snap.cursor_row - scroll;
                        let cursor_x = pane.x + pad + snap.cursor_col as f32 * char_w;
                        let cursor_y = pane.y + pad + screen_row as f32 * line_h;
                        let rect = Rect::new(cursor_x, cursor_y, char_w, line_h);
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
                    let badge_w = 20.0 * sf;
                    for (i, rect) in layout.rects.iter().enumerate() {
                        // En zoom el único panel visible representa la sesión enfocada.
                        let session = if zoomed { self.focused } else { i };
                        let editing = self.label_mode && session == self.focused;

                        // Título del panel en la franja superior (izquierda).
                        let label_text = if editing {
                            format!("{}_", self.label_buffer)
                        } else {
                            self.labels.get(session).cloned().unwrap_or_default()
                        };
                        if !label_text.is_empty() {
                            let reserve = if zoomed { 12.0 * sf } else { badge_w + 14.0 * sf };
                            let label_w = (rect.w - reserve).max(1.0);
                            let color = if session == self.focused {
                                theme.executable_color
                            } else {
                                theme.dir_color
                            };
                            overlays.push(Overlay {
                                rect: Rect::new(
                                    rect.x + 6.0 * sf,
                                    rect.y + 3.0 * sf,
                                    label_w,
                                    OVERLAY_LINE_HEIGHT * sf,
                                ),
                                text: label_text,
                                color,
                            });
                        }

                        // Número de panel (esquina superior derecha), solo sin zoom.
                        if !zoomed {
                            overlays.push(Overlay {
                                rect: Rect::new(
                                    rect.x + rect.w - badge_w - 4.0 * sf,
                                    rect.y + 2.0 * sf,
                                    badge_w,
                                    OVERLAY_LINE_HEIGHT * sf,
                                ),
                                text: format!("{}", i + 1),
                                color: theme.dir_color,
                            });
                        }
                    }
                    if self.command_mode {
                        let cmd_w = 220.0 * sf;
                        let cmd_h = OVERLAY_LINE_HEIGHT * sf + 4.0 * sf;
                        let cmd_x = (ctx.size.width as f32 - cmd_w) / 2.0;
                        let cmd_y = 4.0 * sf;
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
                                let inner_h = (sp_h - 2.0 * pad).max(1.0);
                                let visible_lines = (inner_h / line_h) as usize;
                                let scroll = snap.rows.saturating_sub(visible_lines);
                                if snap.cursor_row >= scroll {
                                    let screen_row = snap.cursor_row - scroll;
                                    let cx = sp_x + pad + snap.cursor_col as f32 * char_w;
                                    let cy = sp_y + pad + screen_row as f32 * line_h;
                                    let cr = Rect::new(cx, cy, char_w, line_h);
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
                        &text_rects,
                        &grids,
                        highlight,
                        render_theme,
                        final_cursor,
                        &overlays,
                        spotlight.as_ref(),
                        &selection_rects,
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

/// Extrae el texto de la selección desde un snapshot de grilla. Recorta los
/// espacios finales de cada fila y une las filas con salto de línea.
fn extract_selection(snap: &GridSnapshot, sel: &Selection) -> String {
    let cols = snap.cols;
    if cols == 0 || snap.rows == 0 {
        return String::new();
    }
    let (start, end) = sel.ordered();
    let last_row = end.0.min(snap.rows - 1);
    let mut out = String::new();
    for r in start.0..=last_row {
        let c0 = if r == start.0 { start.1 } else { 0 };
        let c1 = if r == end.0 { end.1 } else { cols - 1 };
        let c1 = c1.min(cols - 1);
        let mut line = String::new();
        if c1 >= c0 {
            for c in c0..=c1 {
                line.push(snap.cells[r * cols + c].ch);
            }
        }
        out.push_str(line.trim_end());
        if r != last_row {
            out.push('\n');
        }
    }
    out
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
