//! Packed I420 to RGB conversion for the texture upload.
use crate::net::Picture;
pub fn rgb(p: &Picture) -> Option<Vec<u8>> {
    let w = p.width as usize;
    let h = p.height as usize;
    if w == 0
        || h == 0
        || w % 2 != 0
        || h % 2 != 0
        || p.i420.len() != w.checked_mul(h)?.checked_mul(3)? / 2
    {
        return None;
    }
    let y_size = w * h;
    let mut rgb = Vec::with_capacity(y_size * 3);
    for y in 0..h {
        for x in 0..w {
            let c = i32::from(p.i420[y * w + x]) - 16;
            let uv = (y / 2) * (w / 2) + x / 2;
            let d = i32::from(p.i420[y_size + uv]) - 128;
            let e = i32::from(p.i420[y_size + y_size / 4 + uv]) - 128;
            for v in [
                (298 * c + 409 * e + 128) >> 8,
                (298 * c - 100 * d - 208 * e + 128) >> 8,
                (298 * c + 516 * d + 128) >> 8,
            ] {
                rgb.push(v.clamp(0, 255) as u8);
            }
        }
    }
    Some(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limited_range_black_white_and_invalid_planes() {
        let mut picture = Picture {
            width: 2,
            height: 2,
            i420: vec![16, 235, 16, 235, 128, 128],
            decoded: std::time::Instant::now(),
        };
        assert_eq!(
            rgb(&picture).unwrap(),
            vec![0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 255, 255]
        );
        picture.i420.pop();
        assert!(rgb(&picture).is_none());
    }
}
