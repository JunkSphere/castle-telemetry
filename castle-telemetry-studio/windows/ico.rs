//! Single-resource ICO files for the executable and Windows shell links.
pub const SHELL_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64];

// ICONDIR with one 32-bit DIB per shell size, including an aligned AND mask.
pub fn encode(sizes: &[usize], mut rgba: impl FnMut(usize) -> Vec<u8>) -> Vec<u8> {
    let mut data = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    data.resize(6 + sizes.len() * 16, 0);
    for (i, n) in sizes.iter().copied().enumerate() {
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
