//! Conservative border trimming in displayed page coordinates.
pub const FULL: [f32; 4] = [0., 0., 1., 1.];

pub fn detect(w: usize, h: usize, pixel: impl Fn(usize, usize) -> [u8; 3]) -> [f32; 4] {
    if w < 16 || h < 16 {
        return FULL;
    }
    let corners = [
        pixel(0, 0),
        pixel(w - 1, 0),
        pixel(0, h - 1),
        pixel(w - 1, h - 1),
    ];
    let distance = |a: [u8; 3], b: [u8; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(y))
            .max()
            .unwrap_or(0)
    };
    // Only trim a uniform neutral paper or black border. Full-bleed color artwork is common.
    let bg = corners[0];
    if !(bg.iter().all(|&v| v > 220) || bg.iter().all(|&v| v < 32))
        || corners.iter().any(|&v| distance(v, bg) > 16)
    {
        return FULL;
    }
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0;
    let mut y1 = 0;
    for y in 0..h {
        for x in 0..w {
            if distance(pixel(x, y), bg) > 22 {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return FULL;
    }
    // Keep a small safety margin and at least half the original page along either axis.
    let pad = 0.015;
    [
        (x0 as f32 / w as f32 - pad).clamp(0., 0.25),
        (y0 as f32 / h as f32 - pad).clamp(0., 0.25),
        (x1 as f32 / w as f32 + pad).clamp(0.75, 1.),
        (y1 as f32 / h as f32 + pad).clamp(0.75, 1.),
    ]
}
pub fn adjust([l, t, r, b]: [f32; 4], padding: f32) -> [f32; 4] {
    let p = padding.clamp(-0.1, 0.25);
    [
        (l - p).max(0.),
        (t - p).max(0.),
        (r + p).min(1.),
        (b + p).min(1.),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_caption_and_full_bleed() {
        let bounds = detect(100, 100, |x, y| {
            if (20..80).contains(&x) && ((15..66).contains(&y) || y == 85) {
                [0; 3]
            } else {
                [255; 3]
            }
        });
        assert!(bounds[0] > 0.1 && bounds[3] > 0.85);
        assert_eq!(adjust(bounds, 0.25), FULL);
        assert_eq!(detect(80, 80, |_, _| [123, 23, 99]), FULL);
    }
}
