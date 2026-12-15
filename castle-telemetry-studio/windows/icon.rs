//! A single blue tile for the welcome screen, the window and Windows Explorer.
const BLUE: [u8; 3] = [99, 173, 246];

pub fn rgba(n: usize) -> Vec<u8> {
    // Radius is one quarter of the side. Antialias only the curved corners
    // and keep the RGB values constant to avoid fringes on light backgrounds.
    const S: usize = 8;
    let radius = n as f64 / 4.0;
    let mut pixels = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let u = x.min(n - x - 1) as f64;
            let v = y.min(n - y - 1) as f64;
            let alpha = if u >= radius || v >= radius {
                255
            } else {
                let mut covered = 0usize;
                for j in 0..S {
                    let dy = (radius - v - (j as f64 + 0.5) / S as f64).max(0.0);
                    for i in 0..S {
                        let dx = (radius - u - (i as f64 + 0.5) / S as f64).max(0.0);
                        covered += usize::from(dx * dx + dy * dy <= radius * radius);
                    }
                }
                ((covered * 255 + S * S / 2) / (S * S)) as u8
            };
            pixels.extend(BLUE);
            pixels.push(alpha);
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
