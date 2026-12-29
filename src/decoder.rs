use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::nal_units;

/// Decodes H.264 Annex-B access units into top-down BGRA pixels.
pub struct H264Decoder {
    decoder: Decoder,
}

impl H264Decoder {
    pub fn new() -> Result<Self, String> {
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let decoder = Decoder::with_api_config(OpenH264API::from_source(), config)
            .map_err(|error| error.to_string())?;
        Ok(Self { decoder })
    }

    /// Feeds one Annex-B access unit and writes the newest decoded picture, when there is one.
    ///
    /// Returns the picture dimensions. `bgra` is resized to `width * height * 4`.
    pub fn decode(&mut self, access_unit: &[u8], bgra: &mut Vec<u8>) -> Option<(u32, u32)> {
        let mut size = None;
        for unit in nal_units(access_unit) {
            match self.decoder.decode(unit) {
                Ok(Some(yuv)) => {
                    size = write_bgra(&yuv, bgra).or(size);
                }
                Ok(None) => {}
                Err(error) => log::debug!("h264: {error}"),
            }
        }
        match self.decoder.flush_remaining() {
            Ok(frames) => {
                for yuv in frames {
                    size = write_bgra(&yuv, bgra).or(size);
                }
            }
            Err(error) => log::debug!("h264 flush: {error}"),
        }
        size
    }

    /// Whether the access unit carries a sequence parameter set, which marks a format change.
    pub fn starts_new_sequence(access_unit: &[u8]) -> bool {
        nal_units(access_unit).any(|unit| nal_type(unit) == Some(7))
    }
}

fn nal_type(unit: &[u8]) -> Option<u8> {
    let start = unit.iter().position(|&byte| byte != 0)?;
    if unit[start] != 1 {
        return None;
    }
    unit.get(start + 1).map(|header| header & 0x1f)
}

const Y_COEFF: i32 = 76309;
const RV_COEFF: i32 = 104597;
const GV_COEFF: i32 = -53279;
const GU_COEFF: i32 = -25675;
const BU_COEFF: i32 = 132201;
const ROUND: i32 = 1 << 15;

fn write_bgra(yuv: &DecodedYUV<'_>, bgra: &mut Vec<u8>) -> Option<(u32, u32)> {
    let (width, height) = yuv.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    bgra.resize(width * height * 4, 0);
    if width % 8 == 0 && height >= 2 {
        yuv.write_rgba8(bgra);
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
    } else {
        convert_bgra420(
            yuv.y(),
            yuv.u(),
            yuv.v(),
            (width, height),
            yuv.strides(),
            bgra,
        );
    }
    Some((width as u32, height as u32))
}

// Limited-range BT.601 in 16-bit fixed point, matching openh264's f32 coefficients.
fn convert_bgra420(
    y_plane: &[u8],
    u_plane: &[u8],
    v_plane: &[u8],
    (width, height): (usize, usize),
    (y_stride, u_stride, v_stride): (usize, usize, usize),
    dst: &mut [u8],
) {
    let chroma_width = width / 2;
    for row in 0..height {
        let y_row = &y_plane[row * y_stride..][..width];
        let chroma_row = row / 2;
        let u_row = &u_plane[chroma_row * u_stride..][..chroma_width];
        let v_row = &v_plane[chroma_row * v_stride..][..chroma_width];
        let dst_row = &mut dst[row * width * 4..(row + 1) * width * 4];
        for ((ys, (u, v)), out) in y_row
            .chunks_exact(2)
            .zip(u_row.iter().zip(v_row))
            .zip(dst_row.chunks_exact_mut(8))
        {
            let (rv, gv, bu) = chroma_offsets(*u, *v);
            let p0 = bgr(ys[0], rv, gv, bu);
            let p1 = bgr(ys[1], rv, gv, bu);
            out.copy_from_slice(&[p0[0], p0[1], p0[2], 255, p1[0], p1[1], p1[2], 255]);
        }
    }
}

#[inline]
fn chroma_offsets(u: u8, v: u8) -> (i32, i32, i32) {
    let u = i32::from(u) - 128;
    let v = i32::from(v) - 128;
    (
        RV_COEFF * v + ROUND,
        GV_COEFF * v + GU_COEFF * u + ROUND,
        BU_COEFF * u + ROUND,
    )
}

#[inline]
fn bgr(y: u8, rv: i32, gv: i32, bu: i32) -> [u8; 3] {
    let luma = Y_COEFF * (i32::from(y) - 16);
    let r = ((luma + rv) >> 16).clamp(0, 255) as u8;
    let g = ((luma + gv) >> 16).clamp(0, 255) as u8;
    let b = ((luma + bu) >> 16).clamp(0, 255) as u8;
    [b, g, r]
}

#[cfg(test)]
pub(crate) fn sample_access_units() -> Vec<&'static [u8]> {
    let data = include_bytes!("../tests/data/sample.h264");
    let mut starts = Vec::new();
    for index in 0..data.len().saturating_sub(5) {
        if data[index..].starts_with(&[0, 0, 0, 1, 0x09]) {
            starts.push(index);
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, &start)| {
            let end = starts.get(i + 1).copied().unwrap_or(data.len());
            &data[start..end]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sample_stream_to_bgra() {
        let mut decoder = H264Decoder::new().unwrap();
        let mut bgra = Vec::new();
        let mut last = None;
        for unit in sample_access_units() {
            if let Some(size) = decoder.decode(unit, &mut bgra) {
                last = Some(size);
            }
        }
        let (width, height) = last.expect("sample stream produced a picture");
        assert_eq!((width, height), (320, 240));
        assert_eq!(bgra.len(), 320 * 240 * 4);
        assert!(bgra.chunks_exact(4).all(|pixel| pixel[3] == 255));
        let first = &bgra[..4];
        assert!(
            bgra.chunks_exact(4).any(|pixel| pixel != first),
            "test picture should not be a single flat colour"
        );
    }

    #[test]
    fn converts_padded_non_simd_frame_with_opaque_alpha() {
        let y_plane = [
            81, 81, 128, 128, 41, 41, 0xAA, 0xAA, 145, 145, 200, 200, 180, 180, 0xBB, 0xBB,
        ];
        let u_plane = [90, 128, 240, 0xCC, 0xCC];
        let v_plane = [240, 128, 110, 0xDD, 0xDD, 0xDD];
        let mut dst = [0u8; 6 * 2 * 4];
        convert_bgra420(&y_plane, &u_plane, &v_plane, (6, 2), (8, 5, 6), &mut dst);
        assert_eq!(
            dst,
            [
                0, 0, 254, 255, 0, 0, 254, 255, 130, 130, 130, 255, 130, 130, 130, 255, 255, 0, 0,
                255, 255, 0, 0, 255, 74, 74, 255, 255, 74, 74, 255, 255, 214, 214, 214, 255, 214,
                214, 214, 255, 255, 162, 162, 255, 255, 162, 162, 255,
            ]
        );
    }

    #[test]
    fn recognizes_access_units_with_a_sequence_parameter_set() {
        let units = sample_access_units();
        assert!(H264Decoder::starts_new_sequence(units[0]));
        assert!(!H264Decoder::starts_new_sequence(units[1]));
        assert!(H264Decoder::starts_new_sequence(units[10]));
    }
}
