/// Scales top-down BGRA pixels with area averaging when shrinking and bilinear filtering otherwise.
#[derive(Default)]
pub struct Scaler {
    scratch: Vec<u8>,
}

impl Scaler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws the whole source into the destination region at `(x, y)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        src: &[u8],
        src_width: usize,
        src_height: usize,
        dst: &mut [u8],
        dst_stride: usize,
        x: usize,
        y: usize,
        dst_width: usize,
        dst_height: usize,
    ) {
        if src_width == 0
            || src_height == 0
            || dst_width == 0
            || dst_height == 0
            || src.len() < src_width * src_height * 4
            || dst.len() < dst_stride * (y + dst_height)
            || x + dst_width > dst_stride / 4
        {
            return;
        }
        if src_width == dst_width && src_height == dst_height {
            copy_rows(
                src,
                src_width * 4,
                &mut dst[y * dst_stride + x * 4..],
                dst_stride,
                src_height,
                src_width * 4,
            );
        } else if dst_width <= src_width && dst_height <= src_height {
            self.draw_area(
                src, src_width, src_height, dst, dst_stride, x, y, dst_width, dst_height,
            );
        } else {
            draw_bilinear(
                src, src_width, src_height, dst, dst_stride, x, y, dst_width, dst_height,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_area(
        &mut self,
        src: &[u8],
        src_width: usize,
        src_height: usize,
        dst: &mut [u8],
        dst_stride: usize,
        x: usize,
        y: usize,
        dst_width: usize,
        dst_height: usize,
    ) {
        self.scratch.resize(dst_width * src_height * 4, 0);
        let horizontal = spans(src_width, dst_width);
        for sy in 0..src_height {
            let src_row = &src[sy * src_width * 4..(sy + 1) * src_width * 4];
            let out_row = &mut self.scratch[sy * dst_width * 4..(sy + 1) * dst_width * 4];
            for (dx, &(start, end, scale)) in horizontal.iter().enumerate() {
                let mut sums = [0u32; 3];
                for pixel in src_row[start * 4..end * 4].chunks_exact(4) {
                    sums[0] += u32::from(pixel[0]);
                    sums[1] += u32::from(pixel[1]);
                    sums[2] += u32::from(pixel[2]);
                }
                let out = &mut out_row[dx * 4..dx * 4 + 4];
                out[0] = average(sums[0], scale);
                out[1] = average(sums[1], scale);
                out[2] = average(sums[2], scale);
                out[3] = 255;
            }
        }
        let vertical = spans(src_height, dst_height);
        for (dy, &(start, end, scale)) in vertical.iter().enumerate() {
            let out_row = &mut dst
                [(y + dy) * dst_stride + x * 4..(y + dy) * dst_stride + (x + dst_width) * 4];
            for dx in 0..dst_width {
                let mut sums = [0u32; 3];
                for sy in start..end {
                    let pixel = &self.scratch[(sy * dst_width + dx) * 4..];
                    sums[0] += u32::from(pixel[0]);
                    sums[1] += u32::from(pixel[1]);
                    sums[2] += u32::from(pixel[2]);
                }
                let out = &mut out_row[dx * 4..dx * 4 + 4];
                out[0] = average(sums[0], scale);
                out[1] = average(sums[1], scale);
                out[2] = average(sums[2], scale);
                out[3] = 255;
            }
        }
    }
}

fn spans(src: usize, dst: usize) -> Vec<(usize, usize, u32)> {
    (0..dst)
        .map(|index| {
            let start = index * src / dst;
            let end = ((index + 1) * src / dst).max(start + 1).min(src);
            (start, end, 65_536 / (end - start) as u32)
        })
        .collect()
}

fn average(sum: u32, scale: u32) -> u8 {
    ((sum * scale + 32_768) >> 16) as u8
}

fn copy_rows(
    src: &[u8],
    src_stride: usize,
    dst: &mut [u8],
    dst_stride: usize,
    rows: usize,
    row_len: usize,
) {
    for row in 0..rows {
        let source = &src[row * src_stride..row * src_stride + row_len];
        let target = &mut dst[row * dst_stride..row * dst_stride + row_len];
        target.copy_from_slice(source);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bilinear(
    src: &[u8],
    src_width: usize,
    src_height: usize,
    dst: &mut [u8],
    dst_stride: usize,
    x: usize,
    y: usize,
    dst_width: usize,
    dst_height: usize,
) {
    for dy in 0..dst_height {
        let y_pos = source_position(dy, dst_height, src_height);
        let y0 = (y_pos >> 16) as usize;
        let y1 = (y0 + 1).min(src_height - 1);
        let fy = ((y_pos >> 8) & 0xff) as u32;
        let row0 = &src[y0 * src_width * 4..(y0 + 1) * src_width * 4];
        let row1 = &src[y1 * src_width * 4..(y1 + 1) * src_width * 4];
        let out_row =
            &mut dst[(y + dy) * dst_stride + x * 4..(y + dy) * dst_stride + (x + dst_width) * 4];
        for dx in 0..dst_width {
            let x_pos = source_position(dx, dst_width, src_width);
            let x0 = (x_pos >> 16) as usize;
            let x1 = (x0 + 1).min(src_width - 1);
            let fx = ((x_pos >> 8) & 0xff) as u32;
            let p00 = &row0[x0 * 4..x0 * 4 + 4];
            let p10 = &row0[x1 * 4..x1 * 4 + 4];
            let p01 = &row1[x0 * 4..x0 * 4 + 4];
            let p11 = &row1[x1 * 4..x1 * 4 + 4];
            let out = &mut out_row[dx * 4..dx * 4 + 4];
            for channel in 0..3 {
                let top = u32::from(p00[channel]) * (256 - fx) + u32::from(p10[channel]) * fx;
                let bottom = u32::from(p01[channel]) * (256 - fx) + u32::from(p11[channel]) * fx;
                out[channel] = ((top * (256 - fy) + bottom * fy) >> 16) as u8;
            }
            out[3] = 255;
        }
    }
}

fn source_position(dst_index: usize, dst_len: usize, src_len: usize) -> u64 {
    let numerator = (2 * dst_index as i64 + 1) * src_len as i64 - dst_len as i64;
    let position = numerator * 32_768 / dst_len as i64;
    position.clamp(0, ((src_len - 1) as i64) << 16) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(buffer: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let offset = (y * width + x) * 4;
        buffer[offset..offset + 4].try_into().unwrap()
    }

    #[test]
    fn upscales_with_bilinear_interpolation() {
        let src = [0, 0, 0, 255, 255, 255, 255, 255];
        let mut dst = vec![0u8; 4 * 4];
        Scaler::new().draw(&src, 2, 1, &mut dst, 16, 0, 0, 4, 1);
        assert_eq!(pixel(&dst, 4, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&dst, 4, 1, 0)[0], 63);
        assert_eq!(pixel(&dst, 4, 2, 0)[0], 191);
        assert_eq!(pixel(&dst, 4, 3, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn downscales_with_area_averaging() {
        let src = [
            0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255,
        ];
        let mut dst = vec![0u8; 2 * 4];
        Scaler::new().draw(&src, 4, 1, &mut dst, 8, 0, 0, 2, 1);
        assert_eq!(pixel(&dst, 2, 0, 0), [128, 128, 128, 255]);
        assert_eq!(pixel(&dst, 2, 1, 0), [128, 128, 128, 255]);
    }

    #[test]
    fn draws_into_an_offset_region_without_touching_the_border() {
        let src = [
            10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
        ];
        let mut dst = vec![9u8; 4 * 4 * 4];
        Scaler::new().draw(&src, 2, 2, &mut dst, 16, 1, 1, 2, 2);
        assert_eq!(pixel(&dst, 4, 0, 0), [9, 9, 9, 9]);
        assert_eq!(pixel(&dst, 4, 1, 1), [10, 20, 30, 255]);
        assert_eq!(pixel(&dst, 4, 2, 2), [100, 110, 120, 255]);
        assert_eq!(pixel(&dst, 4, 3, 1), [9, 9, 9, 9]);
    }
}
