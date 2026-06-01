use crate::layout::geometry::Rect;

#[derive(Debug, Clone, Copy)]
pub struct RadialConfig {
    /// Separación entre paneles, en píxeles.
    pub gap: f32,
    /// Margen exterior del área disponible, en píxeles.
    pub margin: f32,
}

impl Default for RadialConfig {
    fn default() -> Self {
        Self {
            gap: 12.0,
            margin: 16.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RadialLayout {
    pub rects: Vec<Rect>,
    /// Índice del panel "central" (M para n≥5, 0 para n≤4).
    #[allow(dead_code)]
    pub center_index: usize,
}

/// Reglas:
/// - 1: pantalla completa.
/// - 2, 3, 4: franjas horizontales de igual altura.
/// - 5: tres franjas; la del medio dividida en 3 columnas (L, M, R).
/// - 6: top añade segunda columna.
/// - 7: bottom añade segunda columna.
/// - 8: top añade tercera columna (prioridad a quien tiene más espacio).
/// - 9: bottom añade tercera columna.
/// - 10+: ciclo de 8 ops que añaden una fila a la celda objetivo:
///   top[0], top[1], top[2], bot[0], bot[1], bot[2], L, R.
///   La columna central M nunca se subdivide.
pub fn compute(area: Rect, count: usize, cfg: &RadialConfig) -> RadialLayout {
    if count == 0 {
        return RadialLayout { rects: Vec::new(), center_index: 0 };
    }
    let inner = area.shrink(cfg.margin);
    let mut rects = Vec::with_capacity(count);

    if count == 1 {
        rects.push(inner);
        return RadialLayout { rects, center_index: 0 };
    }

    if count <= 4 {
        push_horizontal_stripes(&mut rects, inner, count, cfg.gap);
        return RadialLayout { rects, center_index: 0 };
    }

    // Baseline n=5.
    let mut top_rows: Vec<usize> = vec![1];
    let mut bot_rows: Vec<usize> = vec![1];
    let mut l_rows: usize = 1;
    let mut r_rows: usize = 1;

    for op in 0..(count - 5) {
        match op {
            0 | 2 => top_rows.push(1),
            1 | 3 => bot_rows.push(1),
            _ => match (op - 4) % 8 {
                0 => top_rows[0] += 1,
                1 => top_rows[1] += 1,
                2 => top_rows[2] += 1,
                3 => bot_rows[0] += 1,
                4 => bot_rows[1] += 1,
                5 => bot_rows[2] += 1,
                6 => l_rows += 1,
                7 => r_rows += 1,
                _ => unreachable!(),
            },
        }
    }

    let top_count = top_rows.len();
    let bot_count = bot_rows.len();
    let stripe_h = ((inner.h - 2.0 * cfg.gap) / 3.0).max(0.0);
    let mid_y = inner.y + stripe_h + cfg.gap;
    let bot_y = mid_y + stripe_h + cfg.gap;

    let top_col_w =
        (inner.w - cfg.gap * top_count.saturating_sub(1) as f32) / top_count as f32;
    let bot_col_w =
        (inner.w - cfg.gap * bot_count.saturating_sub(1) as f32) / bot_count as f32;
    let mid_col_w = ((inner.w - 2.0 * cfg.gap) / 3.0).max(0.0);
    let m_x = inner.x + mid_col_w + cfg.gap;
    let r_x = inner.x + 2.0 * (mid_col_w + cfg.gap);

    for i in 0..top_count {
        let x = inner.x + i as f32 * (top_col_w + cfg.gap);
        push_vertical_column(&mut rects, x, inner.y, top_col_w, stripe_h, top_rows[i], cfg.gap);
    }
    push_vertical_column(&mut rects, inner.x, mid_y, mid_col_w, stripe_h, l_rows, cfg.gap);
    rects.push(Rect::new(m_x, mid_y, mid_col_w, stripe_h));
    push_vertical_column(&mut rects, r_x, mid_y, mid_col_w, stripe_h, r_rows, cfg.gap);
    for i in 0..bot_count {
        let x = inner.x + i as f32 * (bot_col_w + cfg.gap);
        push_vertical_column(&mut rects, x, bot_y, bot_col_w, stripe_h, bot_rows[i], cfg.gap);
    }

    let total_top: usize = top_rows.iter().sum();
    let center_index = total_top + l_rows;
    RadialLayout { rects, center_index }
}

fn push_horizontal_stripes(out: &mut Vec<Rect>, inner: Rect, n: usize, gap: f32) {
    let each_h = (inner.h - gap * n.saturating_sub(1) as f32) / n as f32;
    for i in 0..n {
        let y = inner.y + i as f32 * (each_h + gap);
        out.push(Rect::new(inner.x, y, inner.w, each_h));
    }
}

fn push_vertical_column(out: &mut Vec<Rect>, x: f32, y: f32, w: f32, h: f32, n: usize, gap: f32) {
    let each_h = (h - gap * n.saturating_sub(1) as f32) / n as f32;
    for i in 0..n {
        let ry = y + i as f32 * (each_h + gap);
        out.push(Rect::new(x, ry, w, each_h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(x, y, w, h)
    }

    fn no_gap() -> RadialConfig {
        RadialConfig { gap: 0.0, margin: 0.0 }
    }

    #[test]
    fn empty_when_count_zero() {
        let r = compute(rect(0.0, 0.0, 100.0, 100.0), 0, &RadialConfig::default());
        assert!(r.rects.is_empty());
    }

    #[test]
    fn single_pane_fills_inner_area() {
        let c = RadialConfig { gap: 0.0, margin: 10.0 };
        let r = compute(rect(0.0, 0.0, 100.0, 100.0), 1, &c);
        assert_eq!(r.rects.len(), 1);
        assert_eq!(r.rects[0], rect(10.0, 10.0, 80.0, 80.0));
    }

    #[test]
    fn two_panes_split_into_two_stripes() {
        let r = compute(rect(0.0, 0.0, 100.0, 100.0), 2, &no_gap());
        assert_eq!(r.rects.len(), 2);
        assert_eq!(r.rects[0], rect(0.0, 0.0, 100.0, 50.0));
        assert_eq!(r.rects[1], rect(0.0, 50.0, 100.0, 50.0));
    }

    #[test]
    fn three_panes_split_into_three_stripes() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 3, &no_gap());
        assert_eq!(r.rects.len(), 3);
        for (i, p) in r.rects.iter().enumerate() {
            assert!(approx(p.h, 30.0));
            assert!(approx(p.w, 90.0));
            assert!(approx(p.y, i as f32 * 30.0));
        }
    }

    #[test]
    fn four_panes_split_into_four_stripes() {
        let r = compute(rect(0.0, 0.0, 100.0, 100.0), 4, &no_gap());
        assert_eq!(r.rects.len(), 4);
        for p in &r.rects {
            assert!(approx(p.h, 25.0));
            assert!(approx(p.w, 100.0));
        }
    }

    #[test]
    fn five_panes_three_stripes_middle_split_into_three() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 5, &no_gap());
        assert_eq!(r.rects.len(), 5);
        assert_eq!(r.rects[0], rect(0.0, 0.0, 90.0, 30.0));   // top
        assert_eq!(r.rects[1], rect(0.0, 30.0, 30.0, 30.0));  // L
        assert_eq!(r.rects[2], rect(30.0, 30.0, 30.0, 30.0)); // M
        assert_eq!(r.rects[3], rect(60.0, 30.0, 30.0, 30.0)); // R
        assert_eq!(r.rects[4], rect(0.0, 60.0, 90.0, 30.0));  // bottom
    }

    #[test]
    fn six_panes_top_splits_in_two() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 6, &no_gap());
        assert_eq!(r.rects.len(), 6);
        assert_eq!(r.rects[0], rect(0.0, 0.0, 45.0, 30.0));
        assert_eq!(r.rects[1], rect(45.0, 0.0, 45.0, 30.0));
        assert_eq!(r.rects[5], rect(0.0, 60.0, 90.0, 30.0));
    }

    #[test]
    fn seven_panes_bottom_splits_in_two() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 7, &no_gap());
        assert_eq!(r.rects.len(), 7);
        assert_eq!(r.rects[5], rect(0.0, 60.0, 45.0, 30.0));
        assert_eq!(r.rects[6], rect(45.0, 60.0, 45.0, 30.0));
    }

    #[test]
    fn eight_panes_top_gets_third_column() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 8, &no_gap());
        assert_eq!(r.rects.len(), 8);
        assert_eq!(r.rects[0], rect(0.0, 0.0, 30.0, 30.0));
        assert_eq!(r.rects[1], rect(30.0, 0.0, 30.0, 30.0));
        assert_eq!(r.rects[2], rect(60.0, 0.0, 30.0, 30.0));
        // bottom still has 2
        assert_eq!(r.rects[6], rect(0.0, 60.0, 45.0, 30.0));
        assert_eq!(r.rects[7], rect(45.0, 60.0, 45.0, 30.0));
    }

    #[test]
    fn nine_panes_bottom_gets_third_column() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 9, &no_gap());
        assert_eq!(r.rects.len(), 9);
        assert_eq!(r.rects[6], rect(0.0, 60.0, 30.0, 30.0));
        assert_eq!(r.rects[7], rect(30.0, 60.0, 30.0, 30.0));
        assert_eq!(r.rects[8], rect(60.0, 60.0, 30.0, 30.0));
    }

    #[test]
    fn ten_panes_subdivides_top_left() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 10, &no_gap());
        assert_eq!(r.rects.len(), 10);
        // top-left now has 2 rows
        assert_eq!(r.rects[0], rect(0.0, 0.0, 30.0, 15.0));
        assert_eq!(r.rects[1], rect(0.0, 15.0, 30.0, 15.0));
        // top-center, top-right unchanged
        assert_eq!(r.rects[2], rect(30.0, 0.0, 30.0, 30.0));
        assert_eq!(r.rects[3], rect(60.0, 0.0, 30.0, 30.0));
    }

    #[test]
    fn twelve_panes_all_top_cells_subdivided() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 12, &no_gap());
        assert_eq!(r.rects.len(), 12);
        // top has 6 cells (3 cols × 2 rows)
        for (i, expected_x) in [0.0, 30.0, 60.0].iter().enumerate() {
            assert_eq!(r.rects[i * 2],     rect(*expected_x, 0.0,  30.0, 15.0));
            assert_eq!(r.rects[i * 2 + 1], rect(*expected_x, 15.0, 30.0, 15.0));
        }
    }

    #[test]
    fn fifteen_panes_all_bottom_cells_subdivided() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 15, &no_gap());
        assert_eq!(r.rects.len(), 15);
        // After top 6 + L 1 + M 1 + R 1 = 9 panels above bottom.
        // Bottom: 3 cols × 2 rows = 6 cells starting at index 9.
        assert_eq!(r.rects[9],  rect(0.0,  60.0, 30.0, 15.0));
        assert_eq!(r.rects[10], rect(0.0,  75.0, 30.0, 15.0));
        assert_eq!(r.rects[14], rect(60.0, 75.0, 30.0, 15.0));
    }

    #[test]
    fn sixteen_panes_subdivides_middle_left() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 16, &no_gap());
        assert_eq!(r.rects.len(), 16);
        // L cells at indices 6, 7
        assert_eq!(r.rects[6], rect(0.0, 30.0, 30.0, 15.0));
        assert_eq!(r.rects[7], rect(0.0, 45.0, 30.0, 15.0));
    }

    #[test]
    fn seventeen_panes_subdivides_middle_right() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 17, &no_gap());
        assert_eq!(r.rects.len(), 17);
        // After top 6 + L 2 + M 1 = 9. R cells at indices 9, 10.
        assert_eq!(r.rects[9],  rect(60.0, 30.0, 30.0, 15.0));
        assert_eq!(r.rects[10], rect(60.0, 45.0, 30.0, 15.0));
    }

    #[test]
    fn eighteen_panes_cycle_restarts_with_top_left() {
        let r = compute(rect(0.0, 0.0, 90.0, 90.0), 18, &no_gap());
        assert_eq!(r.rects.len(), 18);
        // top-left now has 3 rows of height 10 each
        assert_eq!(r.rects[0], rect(0.0,  0.0, 30.0, 10.0));
        assert_eq!(r.rects[1], rect(0.0, 10.0, 30.0, 10.0));
        assert_eq!(r.rects[2], rect(0.0, 20.0, 30.0, 10.0));
    }

    #[test]
    fn middle_column_never_subdivides() {
        for n in 5..=30 {
            let r = compute(rect(0.0, 0.0, 90.0, 90.0), n, &no_gap());
            let m_present = r.rects.iter().any(|p| {
                approx(p.x, 30.0) && approx(p.y, 30.0)
                    && approx(p.w, 30.0) && approx(p.h, 30.0)
            });
            assert!(m_present, "n={}: M (30,30,30,30) should exist", n);
        }
    }

    #[test]
    fn one_rect_per_pane() {
        let c = RadialConfig::default();
        for n in 1..=30 {
            let r = compute(rect(0.0, 0.0, 1000.0, 800.0), n, &c);
            assert_eq!(r.rects.len(), n, "count={}", n);
        }
    }

    #[test]
    fn no_pane_escapes_area() {
        let c = RadialConfig::default();
        let area = rect(0.0, 0.0, 1000.0, 800.0);
        for n in 1..=30 {
            let r = compute(area, n, &c);
            for (i, p) in r.rects.iter().enumerate() {
                assert!(p.x >= area.x - 0.001, "n={}, i={}", n, i);
                assert!(p.y >= area.y - 0.001, "n={}, i={}", n, i);
                assert!(p.x + p.w <= area.x + area.w + 0.001, "n={}, i={}", n, i);
                assert!(p.y + p.h <= area.y + area.h + 0.001, "n={}, i={}", n, i);
            }
        }
    }
}
