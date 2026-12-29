/// Scales top-down BGRA pixels with area averaging when shrinking and bilinear filtering otherwise.
#[derive(Default)]
pub struct Scaler {
    scratch: Vec<u8>,
    horizontal: Axis,
    vertical: Axis,
}

#[derive(Clone, Copy, Default)]
struct Span {
    first: u32,
    last: u32,
    first_weight: u32,
    last_weight: u32,
}

#[derive(Default)]
struct Axis {
    src: usize,
    dst: usize,
    middle_weight: u32,
    spans: Vec<Span>,
}

impl Axis {
    // Coverage weights are fixed-point fractions of the span total and sum to NORMALIZE_SCALE.
    fn prepare(&mut self, src: usize, dst: usize) {
        if self.src == src && self.dst == dst {
            return;
        }
        self.src = src;
        self.dst = dst;
        let source = src as u64;
        let target = dst as u64;
        let middle_weight = target * NORMALIZE_SCALE / source;
        self.middle_weight = middle_weight as u32;
        self.spans.clear();
        self.spans.reserve(dst);
        for index in 0..dst {
            let start = index as u64 * source;
            let end = start + source;
            let first = start / target;
            let last = (end - 1) / target;
            let (first_weight, last_weight) = if first == last {
                (NORMALIZE_SCALE as u32, 0)
            } else {
                let first_raw = end.min((first + 1) * target) - start;
                let middle_count = last - first - 1;
                let first_weight = scale_weight(first_raw, source);
                let available = NORMALIZE_SCALE - middle_count * middle_weight;
                let first_weight = first_weight.min(available);
                (first_weight as u32, (available - first_weight) as u32)
            };
            self.spans.push(Span {
                first: first as u32,
                last: last as u32,
                first_weight,
                last_weight,
            });
        }
    }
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
        self.horizontal.prepare(src_width, dst_width);
        self.vertical.prepare(src_height, dst_height);
        self.scratch.resize(dst_width * src_height * 4, 0);
        let horizontal = &self.horizontal;
        let vertical = &self.vertical;
        let horizontal_middle = horizontal.middle_weight;
        let vertical_middle = vertical.middle_weight;
        let scratch = &mut self.scratch;
        let src_row_bytes = src_width * 4;
        let scratch_row_bytes = dst_width * 4;
        for sy in 0..src_height {
            let src_row = &src[sy * src_row_bytes..(sy + 1) * src_row_bytes];
            let out_row = &mut scratch[sy * scratch_row_bytes..(sy + 1) * scratch_row_bytes];
            for (dx, span) in horizontal.spans.iter().enumerate() {
                let first = span.first as usize;
                blend_span(
                    &mut out_row[dx * 4..dx * 4 + 4],
                    &src_row[first * 4..],
                    4,
                    span,
                    horizontal_middle,
                );
            }
        }
        for (dy, span) in vertical.spans.iter().enumerate() {
            let start = (y + dy) * dst_stride + x * 4;
            let out_row = &mut dst[start..start + dst_width * 4];
            let first = span.first as usize;
            blend_span(
                out_row,
                &scratch[first * scratch_row_bytes..],
                scratch_row_bytes,
                span,
                vertical_middle,
            );
        }
    }
}

const NORMALIZE_SHIFT: u32 = 24;
const NORMALIZE_SCALE: u64 = 1 << NORMALIZE_SHIFT;

fn scale_weight(weight: u64, total: u64) -> u64 {
    (weight * NORMALIZE_SCALE + total / 2) / total
}

#[inline]
fn normalize(sum: u32) -> u8 {
    ((sum + (1 << (NORMALIZE_SHIFT - 1))) >> NORMALIZE_SHIFT) as u8
}

#[inline(always)]
fn blend_span(
    out: &mut [u8],
    source: &[u8],
    source_stride: usize,
    span: &Span,
    middle_weight: u32,
) {
    let count = (span.last - span.first) as usize + 1;
    let out_len = out.len();
    if count == 1 {
        out.copy_from_slice(&source[..out_len]);
        if out_len == 4 {
            out[3] = 255;
        }
    } else if count == 2 {
        let last = &source[source_stride..];
        let w0 = span.first_weight;
        let w1 = span.last_weight;
        for (out, (p0, p1)) in out.chunks_exact_mut(4).zip(
            source[..out_len]
                .chunks_exact(4)
                .zip(last[..out_len].chunks_exact(4)),
        ) {
            let s0 = u32::from(p0[0]) * w0 + u32::from(p1[0]) * w1;
            let s1 = u32::from(p0[1]) * w0 + u32::from(p1[1]) * w1;
            let s2 = u32::from(p0[2]) * w0 + u32::from(p1[2]) * w1;
            out[0] = normalize(s0);
            out[1] = normalize(s1);
            out[2] = normalize(s2);
            out[3] = 255;
        }
    } else {
        let last = &source[(count - 1) * source_stride..];
        let middle = &source[source_stride..(count - 1) * source_stride];
        let w0 = span.first_weight;
        let wl = span.last_weight;
        for (index, out) in out.chunks_exact_mut(4).enumerate() {
            let offset = index * 4;
            let p0 = &source[offset..offset + 4];
            let pl = &last[offset..offset + 4];
            let mut s0 = u32::from(p0[0]) * w0 + u32::from(pl[0]) * wl;
            let mut s1 = u32::from(p0[1]) * w0 + u32::from(pl[1]) * wl;
            let mut s2 = u32::from(p0[2]) * w0 + u32::from(pl[2]) * wl;
            for row in middle.chunks_exact(source_stride) {
                let pixel = &row[offset..offset + 4];
                s0 += u32::from(pixel[0]) * middle_weight;
                s1 += u32::from(pixel[1]) * middle_weight;
                s2 += u32::from(pixel[2]) * middle_weight;
            }
            out[0] = normalize(s0);
            out[1] = normalize(s1);
            out[2] = normalize(s2);
            out[3] = 255;
        }
    }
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
    fn downscales_with_fractional_box_coverage() {
        let red = [0, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let green = [0, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 255];
        let mut dst = vec![0u8; 2 * 4];
        let mut scaler = Scaler::new();
        scaler.draw(&red, 3, 1, &mut dst, 8, 0, 0, 2, 1);
        assert_eq!(pixel(&dst, 2, 0, 0), [0, 0, 170, 255]);
        assert_eq!(pixel(&dst, 2, 1, 0), [0, 0, 0, 255]);
        scaler.draw(&green, 3, 1, &mut dst, 8, 0, 0, 2, 1);
        assert_eq!(pixel(&dst, 2, 0, 0), [0, 85, 0, 255]);
        assert_eq!(pixel(&dst, 2, 1, 0), [0, 85, 0, 255]);
    }

    #[test]
    fn downscales_vertically_with_fractional_box_coverage() {
        let src = [0, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut dst = vec![0u8; 2 * 4];
        Scaler::new().draw(&src, 1, 3, &mut dst, 4, 0, 0, 1, 2);
        assert_eq!(pixel(&dst, 1, 0, 0), [0, 0, 170, 255]);
        assert_eq!(pixel(&dst, 1, 0, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn downscales_spans_with_more_than_two_taps() {
        let src = [
            255, 0, 0, 255, 0, 0, 0, 255, 100, 0, 0, 255, 200, 0, 0, 255, 0, 0, 0, 255,
        ];
        let mut horizontal = vec![0u8; 2 * 4];
        Scaler::new().draw(&src, 5, 1, &mut horizontal, 8, 0, 0, 2, 1);
        assert_eq!(pixel(&horizontal, 2, 0, 0), [122, 0, 0, 255]);
        assert_eq!(pixel(&horizontal, 2, 1, 0), [100, 0, 0, 255]);
        let mut vertical = vec![0u8; 2 * 4];
        Scaler::new().draw(&src, 1, 5, &mut vertical, 4, 0, 0, 1, 2);
        assert_eq!(pixel(&vertical, 1, 0, 0), [122, 0, 0, 255]);
        assert_eq!(pixel(&vertical, 1, 0, 1), [100, 0, 0, 255]);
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
