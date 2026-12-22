use tao::window::Icon;

const ICON: &[u8] = include_bytes!("../assets/icon.ico");

pub fn window_icon() -> Option<Icon> {
    if ICON.len() < 22 || u16::from_le_bytes([ICON[2], ICON[3]]) != 1 {
        return None;
    }

    let count = u16::from_le_bytes([ICON[4], ICON[5]]) as usize;
    let directory_end = 6usize.checked_add(count.checked_mul(16)?)?;
    if directory_end > ICON.len() {
        return None;
    }

    let mut selected = None;
    for index in 0..count {
        let entry = 6 + index * 16;
        let width = if ICON[entry] == 0 {
            256
        } else {
            ICON[entry] as usize
        };
        let height = if ICON[entry + 1] == 0 {
            256
        } else {
            ICON[entry + 1] as usize
        };
        let image_size = u32::from_le_bytes(ICON[entry + 8..entry + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(ICON[entry + 12..entry + 16].try_into().ok()?) as usize;
        if width == 32 && height == 32 {
            selected = Some((width, height, image_size, offset));
            break;
        }
        if selected.is_none() {
            selected = Some((width, height, image_size, offset));
        }
    }

    let (width, height, image_size, offset) = selected?;
    let image_end = offset.checked_add(image_size)?;
    if width == 0 || height == 0 || image_end > ICON.len() || offset + 40 > image_end {
        return None;
    }
    let dib_header_size = u32::from_le_bytes(ICON[offset..offset + 4].try_into().ok()?) as usize;
    let bits_per_pixel = u16::from_le_bytes(ICON[offset + 14..offset + 16].try_into().ok()?);
    if dib_header_size < 40
        || offset.checked_add(dib_header_size)? > image_end
        || bits_per_pixel != 32
    {
        return None;
    }

    let pixel_offset = offset + dib_header_size;
    let pixel_len = width.checked_mul(height)?.checked_mul(4)?;
    if pixel_offset.checked_add(pixel_len)? > image_end {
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
    fn embedded_icon_contains_all_requested_sizes() {
        assert_eq!(u16::from_le_bytes([ICON[4], ICON[5]]), 4);
        assert_eq!((ICON[6], ICON[7]), (16, 16));
        assert_eq!((ICON[22], ICON[23]), (32, 32));
        assert_eq!((ICON[38], ICON[39]), (48, 48));
        assert_eq!((ICON[54], ICON[55]), (0, 0));
        assert!(window_icon().is_some());
    }
}
