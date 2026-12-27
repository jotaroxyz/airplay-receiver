use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::nal_units;

/// Decodes H.264 Annex-B access units into top-down BGRA pixels.
pub struct H264Decoder {
    decoder: Decoder,
    rgba: Vec<u8>,
}

impl H264Decoder {
    pub fn new() -> Result<Self, String> {
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let decoder = Decoder::with_api_config(OpenH264API::from_source(), config)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            decoder,
            rgba: Vec::new(),
        })
    }

    /// Feeds one Annex-B access unit and writes the newest decoded picture, when there is one.
    ///
    /// Returns the picture dimensions. `bgra` is resized to `width * height * 4`.
    pub fn decode(&mut self, access_unit: &[u8], bgra: &mut Vec<u8>) -> Option<(u32, u32)> {
        let mut size = None;
        for unit in nal_units(access_unit) {
            match self.decoder.decode(unit) {
                Ok(Some(yuv)) => {
                    size = write_bgra(&yuv, &mut self.rgba, bgra).or(size);
                }
                Ok(None) => {}
                Err(error) => log::debug!("h264: {error}"),
            }
        }
        match self.decoder.flush_remaining() {
            Ok(frames) => {
                for yuv in frames {
                    size = write_bgra(&yuv, &mut self.rgba, bgra).or(size);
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

fn write_bgra(yuv: &DecodedYUV<'_>, rgba: &mut Vec<u8>, bgra: &mut Vec<u8>) -> Option<(u32, u32)> {
    let (width, height) = yuv.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    rgba.resize(width * height * 4, 0);
    yuv.write_rgba8(rgba);
    bgra.resize(rgba.len(), 0);
    for (dst, src) in bgra.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
    }
    Some((width as u32, height as u32))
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
    fn recognizes_access_units_with_a_sequence_parameter_set() {
        let units = sample_access_units();
        assert!(H264Decoder::starts_new_sequence(units[0]));
        assert!(!H264Decoder::starts_new_sequence(units[1]));
        assert!(H264Decoder::starts_new_sequence(units[10]));
    }
}
