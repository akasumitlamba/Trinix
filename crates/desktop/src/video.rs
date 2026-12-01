//! H.264 via OpenH264 (compiled in; no system codec packages needed).

use anyhow::{anyhow, Result};
use openh264::{
    decoder::Decoder as H264Decoder,
    encoder::{BitRate, Encoder as H264Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, RateControlMode, UsageType},
    formats::{BgraSliceU8, YUVBuffer, YUVSource},
    OpenH264API,
};

/// Largest width we encode; larger desktops are halved.
const MAX_WIDTH: u32 = 2560;

pub struct Encoder {
    enc: H264Encoder,
    yuv: Option<YUVBuffer>,
    pub w: u32,
    pub h: u32,
    force_key: bool,
}

impl Encoder {
    pub fn new(src_w: u32, src_h: u32) -> Result<Self> {
        let (w, h) = output_size(src_w, src_h);
        let pixels = (w * h) as f32;
        let bitrate = (pixels / (1920.0 * 1080.0) * 8_000_000.0).clamp(2_000_000.0, 16_000_000.0) as u32;
        let cfg = EncoderConfig::new()
            .usage_type(UsageType::ScreenContentRealTime)
            .bitrate(BitRate::from_bps(bitrate))
            .max_frame_rate(FrameRate::from_hz(30.0))
            .rate_control_mode(RateControlMode::Bitrate)
            .intra_frame_period(IntraFramePeriod::from_num_frames(300))
            .skip_frames(false);
        let enc = H264Encoder::with_api_config(OpenH264API::from_source(), cfg).map_err(|e| anyhow!("encoder: {e}"))?;
        Ok(Self { enc, yuv: None, w, h, force_key: true })
    }

    pub fn matches(&self, src_w: u32, src_h: u32) -> bool {
        output_size(src_w, src_h) == (self.w, self.h)
    }

    pub fn request_keyframe(&mut self) {
        self.force_key = true;
    }

    /// Encode a tightly packed BGRA frame. Returns (Annex-B access unit, keyframe).
    pub fn encode(&mut self, src_w: u32, src_h: u32, bgra: &[u8]) -> Result<Option<(Vec<u8>, bool)>> {
        let (w, h) = (self.w as usize, self.h as usize);
        let scaled;
        let packed: &[u8] = if (src_w, src_h) == (self.w, self.h) {
            bgra
        } else {
            scaled = downscale(bgra, src_w as usize, src_h as usize, w, h);
            &scaled
        };
        let yuv = self.yuv.get_or_insert_with(|| YUVBuffer::new(w, h));
        yuv.read_bgra8(BgraSliceU8::new(packed, (w, h)));
        if std::mem::take(&mut self.force_key) {
            self.enc.force_intra_frame();
        }
        let yuv = self.yuv.as_ref().expect("yuv");
        let bs = self.enc.encode(yuv).map_err(|e| anyhow!("encode: {e}"))?;
        let key = matches!(bs.frame_type(), FrameType::IDR | FrameType::I);
        if matches!(bs.frame_type(), FrameType::Skip | FrameType::Invalid) {
            return Ok(None);
        }
        let au = bs.to_vec();
        Ok((!au.is_empty()).then_some((au, key)))
    }
}

fn output_size(w: u32, h: u32) -> (u32, u32) {
    let (mut w, mut h) = (w, h);
    while w > MAX_WIDTH {
        w /= 2;
        h /= 2;
    }
    (w & !1, h & !1)
}

/// Nearest-ish box downscale / crop to (dw, dh).
fn downscale(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![0u8; dw * dh * 4];
    let fx = sw as f32 / dw as f32;
    let fy = sh as f32 / dh as f32;
    for y in 0..dh {
        let sy = ((y as f32 * fy) as usize).min(sh - 1);
        for x in 0..dw {
            let sx = ((x as f32 * fx) as usize).min(sw - 1);
            let s = (sy * sw + sx) * 4;
            let d = (y * dw + x) * 4;
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

pub struct Decoder {
    dec: H264Decoder,
}

pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl Decoder {
    pub fn new() -> Result<Self> {
        Ok(Self { dec: H264Decoder::new().map_err(|e| anyhow!("decoder: {e}"))? })
    }
    pub fn decode(&mut self, annexb: &[u8]) -> Result<Option<Picture>> {
        let Some(yuv) = self.dec.decode(annexb).map_err(|e| anyhow!("decode: {e}"))? else { return Ok(None) };
        let (w, h) = yuv.dimensions();
        let mut rgba = vec![0u8; w * h * 4];
        yuv.write_rgba8(&mut rgba);
        Ok(Some(Picture { w, h, rgba }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let (w, h) = (320u32, 240u32);
        let mut frame = vec![0u8; (w * h * 4) as usize];
        for (i, p) in frame.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[(i % 255) as u8, 120, 40, 255]);
        }
        let mut e = Encoder::new(w, h).unwrap();
        let (au, key) = e.encode(w, h, &frame).unwrap().unwrap();
        assert!(key);
        let mut d = Decoder::new().unwrap();
        let p = d.decode(&au).unwrap().unwrap();
        assert_eq!((p.w, p.h), (320, 240));
        let (au2, key2) = e.encode(w, h, &frame).unwrap().unwrap();
        assert!(!key2);
        assert!(d.decode(&au2).is_ok());
    }
}
