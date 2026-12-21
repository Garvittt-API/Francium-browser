use tao::window::Icon;

const ICON: &[u8] = include_bytes!("../assets/icon.ico");

pub fn window_icon() -> Option<Icon> {
    if ICON.len() < 22 || u16::from_le_bytes([ICON[2], ICON[3]]) != 1 {
        return None;
    }

    let width = if ICON[6] == 0 { 256 } else { ICON[6] as usize };
    let height = if ICON[7] == 0 { 256 } else { ICON[7] as usize };
    let offset = u32::from_le_bytes(ICON[18..22].try_into().ok()?) as usize;
    if width == 0 || height == 0 || offset + 40 > ICON.len() {
        return None;
    }

    let bits_per_pixel = u16::from_le_bytes(ICON[offset + 14..offset + 16].try_into().ok()?);
    if bits_per_pixel != 32 {
        return None;
    }
    let pixel_offset = offset + 40;
    let pixel_len = width.checked_mul(height)?.checked_mul(4)?;
    if pixel_offset + pixel_len > ICON.len() {
        return None;
    }

    let mut rgba = vec![0; pixel_len];
    for y in 0..height {
        let source_y = height - 1 - y;
        for x in 0..width {
            let source = pixel_offset + (source_y * width + x) * 4;
            let target = (y * width + x) * 4;
            rgba[target] = ICON[source + 2];
            rgba[target + 1] = ICON[source + 1];
            rgba[target + 2] = ICON[source];
            rgba[target + 3] = ICON[source + 3];
        }
    }
    Icon::from_rgba(rgba, width as u32, height as u32).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_contains_both_requested_sizes() {
        assert_eq!(u16::from_le_bytes([ICON[4], ICON[5]]), 2);
        assert_eq!((ICON[6], ICON[7]), (32, 32));
        assert_eq!((ICON[22], ICON[23]), (0, 0));
        assert!(window_icon().is_some());
    }
}
