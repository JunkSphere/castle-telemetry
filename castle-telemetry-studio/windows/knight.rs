//! A front-facing blue knight. Rasterise the same design for Explorer and
//! the window. The build needs no drawing library or installed game assets.
type Rgb = [u8; 3];
const INK: Rgb = [17, 29, 45];

fn colour(x: f64, y: f64, small: bool) -> Option<Rgb> {
    // The tile is a rounded square. Mirror the helmet about the centreline.
    let u = x - 32.;
    let a = u.abs();
    let r = ((a - 17.).max(0.).powi(2) + ((y - 32.).abs() - 17.).max(0.).powi(2)).sqrt();
    if r > 14.5 {
        return None;
    }
    let tile = if r > 13.6 { [50, 65, 82] } else { [34, 45, 60] };
    let top = 6.0 + 0.008 * a * a;
    let chin = 57.5 - 0.45 * a;
    let wall = 19.7 - (y - 36.).max(0.) * 0.12;
    if y < top || y > chin || a > wall {
        return Some(tile);
    }
    if y < top + 1.65 || y > chin - 1.85 || a > wall - 1.7 {
        return Some(INK);
    }
    let blue = if y < top + 4.0 {
        [133, 212, 255]
    } else if u > 14. || y > 44. {
        [49, 130, 219]
    } else {
        [91, 177, 250]
    };
    // White cross, V notch and narrow chin guard.
    let stem = if small { 7.4 } else { 6.65 };
    let cross = |pad: f64| {
        (a <= stem + pad && y >= 17.4 - 0.78 * a - pad) || (y >= 32. - pad && y <= 44.8 + pad)
    };
    if !cross(1.55) {
        return Some(blue);
    }
    if !cross(0.) {
        return Some(INK);
    }
    // Cut the eyes along a steep brow. Keep them open at 16px.
    let d = (a - 10.6) / (if small { 6.5 } else { 5.95 });
    let v = (y - 37.15) / (if small { 5.4 } else { 4.75 });
    if d * d + v * v <= 1. && v > -0.46 - d * 0.39 {
        return Some([12, 23, 40]);
    }
    if !small && a < 1.2 && y >= 33.7 && y < 39.4 && a < (y - 33.7) * 0.22 {
        return Some(INK);
    }
    if y > 51.7 - a * 0.45 || u > 14.0 {
        Some([175, 209, 240])
    } else {
        Some([239, 249, 255])
    }
}

pub fn rgba(n: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(n * n * 4);
    const S: usize = 8;
    let step = 64. / (n * S) as f64;
    for y in 0..n {
        for x in 0..n {
            let mut sums = [0u32; 3];
            let mut count = 0;
            for iy in 0..S {
                for ix in 0..S {
                    if let Some(rgb) = colour(
                        ((x * S + ix) as f64 + 0.5) * step,
                        ((y * S + iy) as f64 + 0.5) * step,
                        n <= 24,
                    ) {
                        count += 1;
                        for (sum, c) in sums.iter_mut().zip(rgb) {
                            *sum += u32::from(c);
                        }
                    }
                }
            }
            pixels.extend(sums.map(|v| ((v + count / 2) / count.max(1)) as u8));
            pixels.push(((count * 255 + 32) / 64) as u8);
        }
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
