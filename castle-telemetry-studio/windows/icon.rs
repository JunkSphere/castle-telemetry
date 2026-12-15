//! A single two-colour helmet for the welcome screen, window and Explorer.
const BLUE: [u8; 3] = [99, 173, 246];
const PANEL: [u8; 3] = [27; 3];

// Work in units of helmet height. Fold along the centre line so the two
// halves have exactly the same silhouette, even in the 16 px Windows icon.
const HALF_WIDTH: f64 = 0.32;
const SLOT: f64 = 0.11;
const VISOR: f64 = 0.64;
const JAW: f64 = 0.81;
fn inside(x: f64, y: f64) -> bool {
    if y < VISOR {
        // A flat crown and parallel sides with a small radius at the top.
        let r = 0.025;
        x <= HALF_WIDTH
            && (x <= HALF_WIDTH - r
                || y >= r
                || (x - HALF_WIDTH + r).powi(2) + (y - r).powi(2) <= r * r)
    } else if y < JAW {
        x <= HALF_WIDTH - 0.03 * ((y - VISOR) / (JAW - VISOR))
    } else {
        x <= 0.29 - 0.16 * ((y - JAW) / (1.0 - JAW))
    }
}

fn cross(x: f64, y: f64) -> bool {
    if y < VISOR {
        x <= SLOT && y >= 0.20 - x
    } else {
        y < JAW || (x <= SLOT && y < 0.93)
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
                let v = ((y * S + j) as f64 + 0.5) / scale;
                for i in 0..S {
                    let u = ((x * S + i) as f64 + 0.5 - scale * 0.5).abs() / scale;
                    if inside(u, v) {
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
