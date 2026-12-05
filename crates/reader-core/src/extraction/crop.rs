//! Crop coordinates use fractions of the rendered physical page, including its rotation.

pub type Bounds = [f32; 4];
pub type Point = [f32; 2];

/// The middle grip moves the crop. Edge and corner grips resize it.
pub const GRIPS: [[i8; 2]; 9] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 0],
    [0, 0],
    [1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
];

pub fn valid(b: Bounds) -> bool {
    b.iter().all(|v| (0.0..=1.0).contains(v)) && b[0] < b[2] && b[1] < b[3]
}

pub fn raster_size([w, h]: Point, edge: u16) -> crate::Result<[i32; 2]> {
    if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. || edge == 0 {
        return Err("Invalid PDF page dimensions".into());
    }
    let longest = f64::from(w.max(h));
    Ok([w, h].map(|side| {
        let pixels = f64::from(side) / longest * f64::from(edge);
        pixels.round().max(1.) as i32
    }))
}

/// Include every source pixel touched by the crop, including fractional edge pixels.
pub fn pixels(b: Bounds, [w, h]: [i32; 2]) -> [i32; 4] {
    [
        (b[0] * w as f32).floor() as i32,
        (b[1] * h as f32).floor() as i32,
        (b[2] * w as f32).ceil() as i32,
        (b[3] * h as f32).ceil() as i32,
    ]
}

pub fn position(b: Bounds, grip: [i8; 2]) -> Point {
    std::array::from_fn(|i| match grip[i] {
        -1 => b[i],
        1 => b[i + 2],
        _ => (b[i] + b[i + 2]) * 0.5,
    })
}

pub fn hit(b: Bounds, at: Point, radius: Point) -> Option<[i8; 2]> {
    if !valid(b) {
        return None;
    }
    GRIPS
        .into_iter()
        .filter_map(|grip| {
            let p = position(b, grip);
            let d = ((at[0] - p[0]) / radius[0]).powi(2) + ((at[1] - p[1]) / radius[1]).powi(2);
            (d <= 1.0).then_some((grip, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(grip, _)| grip)
}

pub fn adjust(b: Bounds, from: Point, to: Point, grip: Option<[i8; 2]>) -> Bounds {
    let Some(grip) = grip.filter(|_| valid(b)) else {
        return [
            from[0].min(to[0]),
            from[1].min(to[1]),
            from[0].max(to[0]),
            from[1].max(to[1]),
        ]
        .map(|v| v.clamp(0., 1.));
    };
    let mut result = b;
    for i in 0..2 {
        let delta = to[i] - from[i];
        if grip == [0, 0] {
            let shift = delta.clamp(-b[i], 1. - b[i + 2]);
            result[i] += shift;
            result[i + 2] += shift;
        } else {
            // Keep at least one editable hundredth of a percent, including at the page edge.
            let minimum = 0.0001_f32.min(b[i + 2] - b[i]);
            match grip[i] {
                -1 => result[i] = (b[i] + delta).clamp(0., (b[i + 2] - minimum).max(0.)),
                1 => result[i + 2] = (b[i + 2] + delta).clamp((b[i] + minimum).min(1.), 1.),
                _ => {}
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: Bounds, b: Bounds) {
        assert!(
            a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.00001),
            "{a:?} {b:?}"
        );
    }
    #[test]
    fn raster_dimensions_follow_aspect_ratio_at_any_page_scale() {
        for scale in [1.0e-36, 1., 1.0e30] {
            assert_eq!(
                raster_size([scale, 2. * scale], 4096).unwrap(),
                [2048, 4096]
            );
            assert_eq!(raster_size([2. * scale, scale], 1024).unwrap(), [1024, 512]);
        }
        assert_eq!(raster_size([0.1, 2000.], 2048).unwrap(), [1, 2048]);
        assert!(raster_size([f32::NAN, 1.], 2048).is_err());
    }
    #[test]
    fn drags_use_the_nearest_handle_and_preserve_dimensions_at_boundaries() {
        let b = [0.1, 0.2, 0.6, 0.8];
        let r = [0.025, 0.050];
        let centre = position(b, [0, 0]);
        assert_eq!(hit(b, centre, r), Some([0, 0]));
        near(
            adjust(b, centre, [0.99, 0.98], hit(b, centre, r)),
            [0.5, 0.4, 1., 1.],
        );
        let top = [0.352, 0.218];
        assert_eq!(hit(b, top, r), Some([0, -1]));
        near(
            adjust(b, top, [0.2, top[1] + 0.1], hit(b, top, r)),
            [0.1, 0.3, 0.6, 0.8],
        );
        near(
            adjust(b, [0.2, 0.3], [0.06, 0.9], None),
            [0.06, 0.3, 0.2, 0.9],
        );
        assert!(valid(adjust(b, [0.6, 0.8], [0., 0.], Some([1, 1]))));
    }
}
