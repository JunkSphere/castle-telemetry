//! A single two-colour helmet for the welcome screen, window and Explorer.
const BLUE: [u8; 3] = [99, 173, 246];
const PANEL: [u8; 3] = [27; 3];

// Centre the 64 × 80 tapered helmet in a 100-unit square. Use the same
// mirrored contour for the welcome screen, shell icons and themed windows.
fn half_width(y: f64) -> f64 {
    if y < 0.9 {
        // Slightly arched crown, then a rounded corner.
        28.0 * (y / 0.9).sqrt()
    } else if y < 4.0 {
        let t = ((0.04 + 2.7 * (y - 0.9)).sqrt() - 0.2) / 2.7;
        32.0 - 4.0 * (1.0 - t).powi(2)
    } else if y < 47.5 {
        32.0 - 0.5 * (y - 4.0) / 43.5
    } else if y < 60.5 {
        31.5 - 1.5 * (y - 47.5) / 13.0
    } else if y < 67.0 {
        30.0 - 1.6 * (y - 60.5) / 6.5
    } else if y < 69.0 {
        // A short quadratic curve joins the cheek to the jaw.
        let t = (1.3 - (1.69 - 0.6 * (y - 67.0)).sqrt()) / 0.6;
        28.4 - 0.6 * t - 1.2 * t * t
    } else if y < 79.0 {
        26.6 - 1.66 * (y - 69.0)
    } else {
        6.0 + 4.0 * (80.0 - y).sqrt()
    }
}

fn cross(x: f64, y: f64) -> bool {
    // The two edges of the visor rise towards the outside of the helmet.
    if y < 50.8 - (x - 8.5).max(0.0) * 3.3 / 23.0 {
        x <= 9.5 - (y - 5.4) / 45.4 && y >= 12.5 - x * 7.1 / 9.5
    } else if y < 63.5 - (x - 8.0).max(0.0) * 3.0 / 22.0 {
        true
    } else {
        x <= 8.0 && y < 74.75 - 0.75 * (x / 8.0).powi(2)
    }
}

// Independent shell coverage and ink weight keep antialiased edges clean
// on any background. Precompute at build time, including at each ICO size.
pub fn mask(n: usize) -> Vec<u8> {
    const S: usize = 8;
    let mut pixels = Vec::with_capacity(n * n * 2);
    let scale = (n * S) as f64;
    for y in 0..n {
        for x in 0..n {
            let mut shell = 0usize;
            let mut blue = 0usize;
            for j in 0..S {
                let v = ((y * S + j) as f64 + 0.5) * 100.0 / scale - 10.0;
                if !(0.0..80.0).contains(&v) {
                    continue;
                }
                let edge = half_width(v);
                for i in 0..S {
                    let u = ((x * S + i) as f64 + 0.5 - scale * 0.5).abs() * 100.0 / scale;
                    if u <= edge {
                        shell += 1;
                        blue += usize::from(!cross(u, v));
                    }
                }
            }
            pixels.push(((blue * 255 + shell / 2) / shell.max(1)) as u8);
            pixels.push(((shell * 255 + S * S / 2) / (S * S)) as u8);
        }
    }
    pixels
}

pub fn rgba(n: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(n * n * 4);
    for p in mask(n).chunks_exact(2) {
        let a = u32::from(p[0]);
        for k in 0..3 {
            pixels.push(
                ((u32::from(BLUE[k]) * a + u32::from(PANEL[k]) * (255 - a) + 127) / 255) as u8,
            );
        }
        pixels.push(p[1]);
    }
    pixels
}

// ICONDIR with one 32-bit DIB per shell size, including an aligned AND mask.
pub fn ico() -> Vec<u8> {
    let sizes = [16usize, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut data = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    data.resize(6 + sizes.len() * 16, 0);
    for (i, n) in sizes.into_iter().enumerate() {
        let stride = n.div_ceil(32) * 4;
        let start = data.len();
        let bytes = 40 + n * (4 * n + stride);
        let entry = &mut data[6 + i * 16..][..16];
        entry[..8].copy_from_slice(&[n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        entry[8..12].copy_from_slice(&(bytes as u32).to_le_bytes());
        entry[12..].copy_from_slice(&(start as u32).to_le_bytes());
        for field in [40, n, 2 * n, 1 | (32 << 16), 0, 4 * n * n, 0, 0, 0, 0] {
            data.extend((field as u32).to_le_bytes());
        }
        let mut mask = vec![0u8; n * stride];
        let pixels = rgba(n);
        for (y, row) in pixels.chunks_exact(n * 4).rev().enumerate() {
            for (x, p) in row.chunks_exact(4).enumerate() {
                data.extend([p[2], p[1], p[0], p[3]]);
                if p[3] == 0 {
                    mask[y * stride + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
        data.extend(mask);
        assert_eq!(data.len() - start, bytes);
    }
    data
}
