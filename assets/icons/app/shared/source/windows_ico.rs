// SPDX-License-Identifier: MIT OR Apache-2.0
//! PureCAD's Windows executable icon: the app mark at each size Windows asks for, as 32-bit
//! bitmaps in one .ico (the ICO format: a directory of images, each a BITMAPINFOHEADER and
//! bottom-up BGRA rows, then a 1-bit AND mask).
use super::app_icon;

const SIZES: [usize; 7] = [16, 24, 32, 48, 64, 128, 256];

pub fn encode() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut images = Vec::new();
    for size in SIZES {
        images.push((size, bitmap(size, &app_icon::rgba(size)?)?));
    }
    let count = u16::try_from(images.len())?;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in &images {
        let side = if *size >= 256 { 0 } else { u8::try_from(*size)? };
        out.extend_from_slice(&[side, side, 0, 0]); // width, height, palette, reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&u32::try_from(data.len())?.to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        out.extend_from_slice(&data);
    }
    Ok(out)
}

/// One image: the header, the pixels bottom row first, then an all-clear AND mask (the alpha
/// channel decides transparency).
fn bitmap(size: usize, rgba: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if rgba.len() != size * size * 4 {
        return Err(format!("the {size} px mark has {} bytes", rgba.len()).into());
    }
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + rgba.len() + mask_row * size);
    let side = i32::try_from(size)?;
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&side.to_le_bytes());
    out.extend_from_slice(&(side * 2).to_le_bytes()); // height counts the colour and mask halves
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]); // no compression; sizes and palette left at zero
    for row in rgba.chunks_exact(size * 4).rev() {
        for [r, g, b, a] in row.as_chunks::<4>().0 {
            out.extend_from_slice(&[*b, *g, *r, *a]);
        }
    }
    out.resize(out.len() + mask_row * size, 0);
    Ok(out)
}
