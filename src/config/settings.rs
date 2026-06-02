/// Cantidad máxima de líneas que se preservan en el scrollback de cada panel.
/// Las líneas que pasan por encima del tope visible se guardan acá y se vuelven a
/// renderizar cuando el grid crece (zoom, redimensionar ventana, etc).
/// Ajustá el número según cuánto historial querés conservar (más → más RAM).
pub const SCROLLBACK_LIMIT: usize = 5000;

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub background: [f32; 4],
    pub pane: [f32; 4],
    pub pane_focused: [f32; 4],
    pub text_fg: [u8; 3],
    pub dir_color: [u8; 3],
    pub file_color: [u8; 3],
    pub executable_color: [u8; 3],
    /// Paleta BSD (`LSCOLORS`): 11 pares (fg,bg) — usar `a-h` o `A-H` para colores estándar.
    pub lscolors_bsd: &'static str,
}

impl Theme {
    pub fn wgpu_clear(self) -> wgpu::Color {
        wgpu::Color {
            r: self.background[0] as f64,
            g: self.background[1] as f64,
            b: self.background[2] as f64,
            a: self.background[3] as f64,
        }
    }

    pub fn ls_colors_gnu(self) -> String {
        let d = self.dir_color;
        let f = self.file_color;
        let e = self.executable_color;
        format!(
            "di=38;2;{};{};{}:fi=38;2;{};{};{}:ex=38;2;{};{};{}\
             :ln=38;2;{};{};{}:so=38;2;{};{};{}:pi=38;2;{};{};{}",
            d[0], d[1], d[2],
            f[0], f[1], f[2],
            e[0], e[1], e[2],
            e[0], e[1], e[2],
            e[0], e[1], e[2],
            e[0], e[1], e[2],
        )
    }
}

pub const THEMES: &[Theme] = &[
    Theme {
        name: "Retro",
        background: [0.0, 0.0, 0.0, 1.0],
        pane: [0.0, 0.04, 0.0, 1.0],
        pane_focused: [0.0, 0.0, 0.0, 1.0],
        text_fg: [80, 230, 100],
        dir_color: [180, 255, 120],
        file_color: [80, 230, 100],
        executable_color: [220, 255, 80],
        // BSD: dirs bold green, exec bold yellow
        lscolors_bsd: "CxgxDxhxabegedabagacad",
    },
    Theme {
        name: "Dark Slate",
        background: [0.04, 0.04, 0.06, 1.0],
        pane: [0.10, 0.13, 0.18, 1.0],
        pane_focused: [0.18, 0.30, 0.55, 1.0],
        text_fg: [220, 226, 236],
        dir_color: [100, 180, 255],
        file_color: [220, 226, 236],
        executable_color: [120, 230, 140],
        lscolors_bsd: "ExGxBxDxCxegedabagacad",
    },
    Theme {
        name: "Solarized Dark",
        background: [0.0, 0.17, 0.21, 1.0],
        pane: [0.027, 0.21, 0.26, 1.0],
        pane_focused: [0.15, 0.55, 0.82, 1.0],
        text_fg: [131, 148, 150],
        dir_color: [38, 139, 210],
        file_color: [131, 148, 150],
        executable_color: [133, 153, 0],
        lscolors_bsd: "ExGxBxDxCxegedabagacad",
    },
    Theme {
        name: "Dracula",
        background: [0.157, 0.165, 0.212, 1.0],
        pane: [0.247, 0.259, 0.337, 1.0],
        pane_focused: [0.741, 0.576, 0.976, 1.0],
        text_fg: [248, 248, 242],
        dir_color: [189, 147, 249],
        file_color: [248, 248, 242],
        executable_color: [80, 250, 123],
        lscolors_bsd: "FxGxBxDxCxegedabagacad",
    },
    Theme {
        name: "Light",
        background: [0.93, 0.93, 0.95, 1.0],
        pane: [0.98, 0.98, 0.99, 1.0],
        pane_focused: [0.80, 0.85, 0.95, 1.0],
        text_fg: [30, 35, 50],
        dir_color: [25, 90, 180],
        file_color: [30, 35, 50],
        executable_color: [20, 130, 60],
        lscolors_bsd: "exfxBxDxCxegedabagacad",
    },
];
