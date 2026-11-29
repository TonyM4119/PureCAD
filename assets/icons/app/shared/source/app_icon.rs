//! The PureCAD app icon, shared by desktop, packaging and CLI: an isometric cube with its front
//! corner chamfered (an orange facet), on a dark teal rounded tile. Drawn from
//! `assets/branding/logo/purecad-icon.svg` (256 x 256 units).
type P = (f32, f32);

/// One shape in the SVG's units: its outline, and its vertical gradient from the colour at its
/// top to the colour at its bottom (the same colour twice for a flat fill).
struct Shape {
    outline: Vec<P>,
    top: (f32, [u8; 3]),
    bottom: (f32, [u8; 3]),
}

/// The tile's outline: a rounded square from (8, 8) to (248, 248) with corners of radius 52.
fn tile() -> Vec<P> {
    let (lo, hi, r) = (8.0_f32, 248.0_f32, 52.0_f32);
    let mut v = Vec::new();
    // The corner centres, clockwise from the top right, each with the angle its arc starts at.
    let corners = [(hi - r, lo + r, -90.0_f32), (hi - r, hi - r, 0.0), (lo + r, hi - r, 90.0), (lo + r, lo + r, 180.0)];
    for (cx, cy, start) in corners {
        for k in 0..=12 {
            let a = (start + 90.0 * k as f32 / 12.0).to_radians();
            v.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    v
}

fn shapes() -> Vec<Shape> {
    vec![
        Shape { outline: tile(), top: (8.0, [31, 70, 80]), bottom: (248.0, [10, 27, 33]) },
        // Top face, its front corner cut away by the facet.
        Shape {
            outline: vec![(128.0, 52.0), (200.7, 94.0), (155.6, 120.0), (100.4, 120.0), (55.3, 94.0)],
            top: (52.0, [242, 253, 255]),
            bottom: (120.0, [185, 236, 243]),
        },
        // Left face.
        Shape {
            outline: vec![(55.3, 94.0), (100.4, 120.0), (128.0, 167.9), (128.0, 220.0), (55.3, 178.0)],
            top: (94.0, [60, 196, 209]),
            bottom: (220.0, [60, 196, 209]),
        },
        // Right face.
        Shape {
            outline: vec![(155.6, 120.0), (200.7, 94.0), (200.7, 178.0), (128.0, 220.0), (128.0, 167.9)],
            top: (94.0, [22, 135, 151]),
            bottom: (220.0, [22, 135, 151]),
        },
        // The chamfer's facet.
        Shape { outline: vec![(100.4, 120.0), (155.6, 120.0), (128.0, 167.9)], top: (120.0, [255, 176, 102]), bottom: (167.9, [255, 122, 46]) },
    ]
}

/// The icon's extent in SVG units: left, top, width, height.
const BOUNDS: (f32, f32, f32, f32) = (8.0, 8.0, 240.0, 240.0);

/// This block is the icon image data
pub fn rgba(size: usize) -> Result<Vec<u8>, String> {
    if !(1..=2048).contains(&size) {
        return Err("icon size must be 1..=2048".into());
    }
    // Coverage buffer at 4x4 samples per pixel (2x2 for big sizes), averaged down at the end.
    let ss = if size > 512 { 2 } else { 4 };
    let n = size * ss;
    let mut buf = vec![[0u8; 4]; n * n];
    let (bx, by, bw, bh) = BOUNDS;
    let s = n as f32 / bh; // SVG units -> samples: the icon fills the height
    let (ox, oy) = ((n as f32 - bw * s) / 2.0 - bx * s, -by * s); // and is centred sideways
    // Fill each shape's outline (even-odd spans per row) with its gradient, later shapes on top.
    for shape in shapes() {
        let v: Vec<P> = shape.outline.iter().map(|p| (ox + p.0 * s, oy + p.1 * s)).collect();
        let ((y0, c0), (y1, c1)) = (shape.top, shape.bottom);
        let (top, bottom) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let mut xs = Vec::with_capacity(v.len());
        for y in ((top - 0.5).ceil() as i32).max(0)..=((bottom - 0.5).floor() as i32).min(n as i32 - 1) {
            let cy = y as f32 + 0.5;
            xs.clear();
            for i in 0..v.len() {
                let (a, b) = (v[i], v[(i + 1) % v.len()]);
                if (a.1 <= cy) != (b.1 <= cy) {
                    xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f32::total_cmp);
            // The row's place along the gradient, in SVG units.
            let py = (cy - oy) / s;
            let t = if y1 > y0 { ((py - y0) / (y1 - y0)).clamp(0.0, 1.0) } else { 0.0 };
            let mix = |k: usize| (f32::from(c0[k]) + (f32::from(c1[k]) - f32::from(c0[k])) * t).round() as u8;
            let colour = [mix(0), mix(1), mix(2), 255];
            for &[from, to] in xs.as_chunks::<2>().0 {
                for x in ((from - 0.5).ceil() as i32).max(0)..=((to - 0.5).floor() as i32).min(n as i32 - 1) {
                    buf[y as usize * n + x as usize] = colour;
                }
            }
        }
    }
    // Average each ss x ss block down to one pixel (straight alpha = covered share).
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut cnt) = ([0u32; 3], 0u32);
            for j in 0..ss {
                for i in 0..ss {
                    let p = buf[(y * ss + j) * n + x * ss + i];
                    if p[3] != 0 {
                        cnt += 1;
                        for k in 0..3 {
                            sum[k] += u32::from(p[k]);
                        }
                    }
                }
            }
            if cnt == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let a = 255 * cnt / (ss * ss) as u32;
                rgba.extend_from_slice(&[(sum[0] / cnt) as u8, (sum[1] / cnt) as u8, (sum[2] / cnt) as u8, a as u8]);
            }
        }
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_has_transparent_corners_and_its_colours_at_window_and_package_sizes() {
        for size in [16, 24, 32, 48, 64, 128, 256] {
            let pixels = super::rgba(size).expect("valid size");
            assert_eq!(pixels.len(), size * size * 4);
            // The tile's rounded corners leave the image's corners see-through.
            assert_eq!(pixels.as_chunks::<4>().0[0][3], 0);
            // Teal faces: more blue than red.
            assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 255 && p[2] > p[0]));
        }
        assert!(super::rgba(0).is_err());
        assert!(super::rgba(2049).is_err());
    }

    /// The facet at the cube's front corner is orange: more red than blue.
    #[test]
    fn the_chamfer_facet_is_orange() {
        let size = 256;
        let pixels = super::rgba(size).expect("valid size");
        let s = size as f32 / 240.0;
        let (x, y) = (((128.0 - 8.0) * s) as usize, ((135.0 - 8.0) * s) as usize);
        let p = pixels.as_chunks::<4>().0[y * size + x];
        assert!(p[3] == 255 && p[0] > p[2] + 80, "{p:?}");
    }
}
