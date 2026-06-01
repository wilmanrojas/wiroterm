# wterm

Terminal multi-panel nativo escrito en Rust. Renderiza con GPU, corre un shell real por panel
con su propio PTY, y emula ANSI/VT100 con un parser propio sobre `vte`.

El layout no es libre: sigue un patrón fijo que se acomoda según cuántos paneles haya abiertos.
A partir del quinto panel aparece una columna central que **nunca se subdivide**, rodeada por
franjas superior, inferior y columnas laterales que sí crecen.

## Stack

- `winit` — ventana nativa multiplataforma
- `wgpu` — pipeline en GPU (Metal en macOS, Vulkan en Linux, DX12 en Windows)
- `glyphon` — texto monospace sobre wgpu, con spans coloreados
- `vte` — parser ANSI/VT100
- `portable-pty` — PTY cross-platform (ConPTY en Windows, Unix PTY en macOS/Linux)

## Estado

Funciona:

- N sesiones de shell, una por panel, cada una con su propio buffer ANSI
- Layout que se recalcula al abrir paneles
- Parser ANSI con foreground en 16/256/RGB
- 5 temas pre-armados (Retro, Dark Slate, Solarized Dark, Dracula, Light)
- Zoom toggle, command mode para foco directo, números de panel en la esquina
- Cursor visible en el panel enfocado
- PTY se redimensiona al rect real del panel (el shell se entera del tamaño nuevo)
- Color de archivos/directorios coherente con el tema, vía `LS_COLORS` + `LSCOLORS`

Pendiente:

- Background color por celda (los `bg` ANSI se ignoran en el render)
- Bold/italic/underline (se trackean en el grid pero no se aplican visualmente)
- Cerrar paneles
- Scrollback
- Mouse

## Build

Necesitás Rust estable. Para una experiencia decente:

```sh
cargo run --release
```

El primer build tarda — la cadena de wgpu y glyphon es larga. En desarrollo cotidiano alcanza
con `cargo run`, pero el typing se siente más lento sin optimizaciones.

## Atajos

| Tecla | Acción |
|---|---|
| `Ctrl+=` o `Ctrl++` | Agregar panel + sesión |
| `Ctrl+Tab` | Ciclar foco al siguiente panel |
| `Ctrl+P` + número + `Enter` | Foco directo al panel N |
| `Ctrl+Shift+Z` | Zoom toggle del panel enfocado |
| `Ctrl+;` | Ciclar tema |
| `Esc` | Cancelar command mode |
| `Ctrl+<letra>` | Byte de control al shell (`Ctrl+C`, `Ctrl+D`, etc.) |

## Layout

| Paneles | Distribución |
|---|---|
| 1 | Pantalla completa |
| 2–4 | Franjas horizontales de igual altura |
| 5 | Top + (izq, **centro fijo**, der) + bottom |
| 6 | Top se divide en 2 columnas |
| 7 | Bottom se divide en 2 columnas |
| 8 | Top en 3 columnas |
| 9 | Bottom en 3 columnas |
| 10+ | Ciclo de 8 operaciones que subdivide top[0..2], bottom[0..2], la columna izquierda y la derecha. El centro nunca se toca. |

La idea es que el panel central quede como ancla visual estable mientras los satélites
se van repartiendo el resto del espacio.

## Temas

Definidos en `src/config/settings.rs`. Cada tema declara:

- background de la ventana
- color de paneles inactivos / del enfocado
- color base del texto
- colores para directorios, archivos y ejecutables

Los últimos tres se inyectan al shell vía `LS_COLORS` (formato GNU, RGB exacto) y `LSCOLORS`
(formato BSD, paleta de 8). En macOS el `ls` por defecto es BSD y solo respeta el segundo:
para ver los colores RGB del tema instalá `gls` (`brew install coreutils`) o `eza`.

Las sesiones existentes mantienen los env vars con que arrancaron. Si cambiás tema y querés
que las sesiones actuales se actualicen, hacé `exec $SHELL` o abrí un panel nuevo.

## Licencia

MIT. Ver [LICENSE](LICENSE).

Copyright (c) 2026 Wilman Rojas
