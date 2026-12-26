use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Copy-on-write pixel buffer backed by `Arc<Vec<u32>>`.
/// Cloning `Image` (e.g. across `drawImage`, `drawRegion`, `Sprite.paint`, `TiledLayer.paint`)
/// is an O(1) atomic reference count bump with zero heap allocation, while mutating a mutable
/// offscreen `Image` via `DerefMut` uses `Arc::make_mut`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PixelBuffer(pub Arc<Vec<u32>>);

impl PixelBuffer {
    #[inline]
    pub fn new(vec: Vec<u32>) -> Self {
        Self(Arc::new(vec))
    }

    #[inline]
    pub fn as_slice(&self) -> &[u32] {
        self.0.as_slice()
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u32] {
        Arc::make_mut(&mut self.0).as_mut_slice()
    }
}

impl From<Vec<u32>> for PixelBuffer {
    #[inline]
    fn from(v: Vec<u32>) -> Self {
        Self::new(v)
    }
}

impl Deref for PixelBuffer {
    type Target = [u32];

    #[inline(always)]
    fn deref(&self) -> &[u32] {
        self.0.as_slice()
    }
}

impl DerefMut for PixelBuffer {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [u32] {
        Arc::make_mut(&mut self.0).as_mut_slice()
    }
}

impl serde::Serialize for PixelBuffer {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for PixelBuffer {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let vec = Vec::<u32>::deserialize(deserializer)?;
        Ok(Self::new(vec))
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: PixelBuffer, // RGBA8888 (in memory: byte 0=R, 1=G, 2=B, 3=A)
    pub is_mutable: bool,
    #[serde(default)]
    pub is_opaque: bool,
}

#[inline(always)]
pub fn make_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

#[inline(always)]
pub fn unpack_rgba(pixel: u32) -> (u8, u8, u8, u8) {
    let r = (pixel & 0xFF) as u8;
    let g = ((pixel >> 8) & 0xFF) as u8;
    let b = ((pixel >> 16) & 0xFF) as u8;
    let a = ((pixel >> 24) & 0xFF) as u8;
    (r, g, b, a)
}

impl Image {
    pub fn new_mutable(width: i32, height: i32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let size = (w * h) as usize;
        Self {
            width: w,
            height: h,
            pixels: PixelBuffer::new(vec![make_rgba(255, 255, 255, 255); size]), // Default white
            is_mutable: true,
            is_opaque: false,
        }
    }

    pub fn new_mutable_with_color(width: i32, height: i32, argb: u32) -> Self {
        let a = ((argb >> 24) & 0xFF) as u8;
        let r = ((argb >> 16) & 0xFF) as u8;
        let g = ((argb >> 8) & 0xFF) as u8;
        let b = (argb & 0xFF) as u8;
        let pixel = make_rgba(r, g, b, a);
        let w = width.max(1);
        let h = height.max(1);
        let size = (w * h) as usize;
        Self {
            width: w,
            height: h,
            pixels: PixelBuffer::new(vec![pixel; size]),
            is_mutable: true,
            is_opaque: false,
        }
    }

    pub fn new_immutable(width: i32, height: i32, pixels: Vec<u32>) -> Self {
        let is_opaque = pixels.iter().all(|&p| p >= 0xFF00_0000);
        Self {
            width: width.max(1),
            height: height.max(1),
            pixels: PixelBuffer::new(pixels),
            is_mutable: false,
            is_opaque,
        }
    }

    /// Decode PNG, JPEG, GIF87a/89a, or raw image with non-strict CRC and palette swap support
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
            Self::decode_png_non_strict(bytes)
        } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
            Self::decode_jpeg(bytes)
        } else if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
            Self::decode_gif(bytes)
        } else {
            Err("Unsupported image format".to_string())
        }
    }

    fn decode_gif(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 13 {
            return Err("GIF too short".to_string());
        }
        let lsd_w = u16::from_le_bytes([bytes[6], bytes[7]]) as i32;
        let lsd_h = u16::from_le_bytes([bytes[8], bytes[9]]) as i32;
        let packed = bytes[10];
        let has_gct = (packed & 0x80) != 0;
        let gct_len = if has_gct {
            1usize << ((packed & 0x07) + 1)
        } else {
            0
        };

        let mut pos = 13usize;
        let mut gct: Vec<[u8; 3]> = Vec::with_capacity(gct_len);
        if has_gct {
            let gct_bytes = gct_len * 3;
            if pos + gct_bytes > bytes.len() {
                return Err("GIF truncated GCT".to_string());
            }
            for i in 0..gct_len {
                let off = pos + i * 3;
                gct.push([bytes[off], bytes[off + 1], bytes[off + 2]]);
            }
            pos += gct_bytes;
        }

        let mut transparent_idx: Option<u8> = None;

        while pos < bytes.len() {
            let block = bytes[pos];
            pos += 1;
            match block {
                0x3B => break, // Trailer
                0x21 => {
                    // Extension block
                    if pos >= bytes.len() {
                        break;
                    }
                    let label = bytes[pos];
                    pos += 1;
                    if label == 0xF9 && pos + 5 <= bytes.len() {
                        // Graphic Control Extension
                        let block_size = bytes[pos] as usize;
                        if block_size >= 4 && pos + 1 + block_size <= bytes.len() {
                            let gce_packed = bytes[pos + 1];
                            if (gce_packed & 0x01) != 0 {
                                transparent_idx = Some(bytes[pos + 4]);
                            } else {
                                transparent_idx = None;
                            }
                        }
                        pos += 1 + block_size;
                        // Skip remaining sub-blocks until 0x00
                        while pos < bytes.len() {
                            let sub_len = bytes[pos] as usize;
                            pos += 1;
                            if sub_len == 0 {
                                break;
                            }
                            pos = (pos + sub_len).min(bytes.len());
                        }
                    } else {
                        // Skip generic extension sub-blocks
                        while pos < bytes.len() {
                            let sub_len = bytes[pos] as usize;
                            pos += 1;
                            if sub_len == 0 {
                                break;
                            }
                            pos = (pos + sub_len).min(bytes.len());
                        }
                    }
                }
                0x2C => {
                    // Image Descriptor (9 bytes following 0x2C)
                    if pos + 9 > bytes.len() {
                        return Err("GIF truncated image descriptor".to_string());
                    }
                    let img_x = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
                    let img_y = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
                    let img_w = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]) as usize;
                    let img_h = u16::from_le_bytes([bytes[pos + 6], bytes[pos + 7]]) as usize;
                    let img_packed = bytes[pos + 8];
                    pos += 9;

                    let has_lct = (img_packed & 0x80) != 0;
                    let interlaced = (img_packed & 0x40) != 0;
                    let lct_len = if has_lct {
                        1usize << ((img_packed & 0x07) + 1)
                    } else {
                        0
                    };

                    let mut lct: Vec<[u8; 3]> = Vec::new();
                    if has_lct {
                        let lct_bytes = lct_len * 3;
                        if pos + lct_bytes > bytes.len() {
                            return Err("GIF truncated LCT".to_string());
                        }
                        lct.reserve(lct_len);
                        for i in 0..lct_len {
                            let off = pos + i * 3;
                            lct.push([bytes[off], bytes[off + 1], bytes[off + 2]]);
                        }
                        pos += lct_bytes;
                    }

                    let palette = if has_lct { &lct } else { &gct };

                    if pos >= bytes.len() {
                        return Err("GIF missing LZW min code size".to_string());
                    }
                    let min_code_size = bytes[pos];
                    pos += 1;
                    if !(2..=8).contains(&min_code_size) {
                        return Err("GIF invalid LZW min code size".to_string());
                    }

                    // Collect LZW sub-blocks
                    let mut compressed = Vec::new();
                    while pos < bytes.len() {
                        let sub_len = bytes[pos] as usize;
                        pos += 1;
                        if sub_len == 0 {
                            break;
                        }
                        let end = (pos + sub_len).min(bytes.len());
                        compressed.extend_from_slice(&bytes[pos..end]);
                        pos = end;
                    }

                    let canvas_w = lsd_w.max(img_w as i32).max(1) as usize;
                    let canvas_h = lsd_h.max(img_h as i32).max(1) as usize;
                    if canvas_w > 4096 || canvas_h > 4096 {
                        return Err("GIF dimensions exceed 4096px limit".to_string());
                    }
                    let expected_pixels = img_w.saturating_mul(img_h);
                    let indices = gif_lzw_decompress(&compressed, min_code_size, expected_pixels)?;

                    let mut pixels = vec![0u32; canvas_w * canvas_h];
                    let map_row = |src_row: usize| -> usize {
                        if !interlaced || img_h == 0 {
                            return src_row;
                        }
                        let pass0 = img_h.div_ceil(8);
                        let pass1 = img_h.saturating_sub(4).div_ceil(8);
                        let pass2 = img_h.saturating_sub(2).div_ceil(4);
                        if src_row < pass0 {
                            src_row * 8
                        } else if src_row < pass0 + pass1 {
                            4 + (src_row - pass0) * 8
                        } else if src_row < pass0 + pass1 + pass2 {
                            2 + (src_row - pass0 - pass1) * 4
                        } else {
                            1 + (src_row - pass0 - pass1 - pass2) * 2
                        }
                    };

                    for sy in 0..img_h {
                        let dy = img_y + map_row(sy);
                        if dy >= canvas_h {
                            continue;
                        }
                        for sx in 0..img_w {
                            let dx = img_x + sx;
                            if dx >= canvas_w {
                                continue;
                            }
                            let idx_pos = sy * img_w + sx;
                            let color_idx = if idx_pos < indices.len() {
                                indices[idx_pos]
                            } else {
                                0
                            };
                            if transparent_idx == Some(color_idx) {
                                pixels[dy * canvas_w + dx] = 0x0000_0000;
                            } else if let Some(&[r, g, b]) = palette.get(color_idx as usize) {
                                pixels[dy * canvas_w + dx] = make_rgba(r, g, b, 255);
                            } else {
                                pixels[dy * canvas_w + dx] = 0xFF00_0000;
                            }
                        }
                    }

                    return Ok(Self::new_immutable(canvas_w as i32, canvas_h as i32, pixels));
                }
                _ => break,
            }
        }

        Err("GIF contained no image frames".to_string())
    }

    fn decode_jpeg(bytes: &[u8]) -> Result<Self, String> {
        let options = DecoderOptions::default()
            .jpeg_set_out_colorspace(ColorSpace::RGBA)
            .set_strict_mode(false);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        if let Ok(rgba_bytes) = decoder.decode() {
            if let Some(info) = decoder.info() {
                let w = (info.width as i32).max(1);
                let h = (info.height as i32).max(1);
                let total = (w as usize) * (h as usize);
                let mut pixels = Vec::with_capacity(total);
                if rgba_bytes.len() >= total * 4 {
                    for chunk in rgba_bytes.as_chunks::<4>().0.iter().take(total) {
                        pixels.push(make_rgba(chunk[0], chunk[1], chunk[2], chunk[3]));
                    }
                    return Ok(Self::new_immutable(w, h, pixels));
                } else if rgba_bytes.len() >= total * 3 {
                    for chunk in rgba_bytes.as_chunks::<3>().0.iter().take(total) {
                        pixels.push(make_rgba(chunk[0], chunk[1], chunk[2], 255));
                    }
                    return Ok(Self::new_immutable(w, h, pixels));
                } else if rgba_bytes.len() >= total {
                    for &luma in rgba_bytes.iter().take(total) {
                        pixels.push(make_rgba(luma, luma, luma, 255));
                    }
                    return Ok(Self::new_immutable(w, h, pixels));
                }
            }
        }
        // Fallback for header-only or truncated JPEG streams
        let (w, h) = Self::decode_jpeg_dimensions(bytes).unwrap_or((176, 208));
        let pixels = vec![0xFF202020; (w * h) as usize];
        Ok(Self::new_immutable(w, h, pixels))
    }

    fn decode_jpeg_dimensions(bytes: &[u8]) -> Option<(i32, i32)> {
        if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
            return None;
        }
        let mut pos = 2;
        while pos + 8 < bytes.len() {
            if bytes[pos] != 0xFF {
                pos += 1;
                continue;
            }
            let marker = bytes[pos + 1];
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if pos + 4 > bytes.len() {
                break;
            }
            let length = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
            if (0xC0..=0xC3).contains(&marker) && pos + 9 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as i32;
                let w = u16::from_be_bytes([bytes[pos + 7], bytes[pos + 8]]) as i32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            pos += 2 + length;
        }
        None
    }

    /// Non-strict PNG decoder: ignores all CRC32 and Adler32 checksums
    fn decode_png_non_strict(bytes: &[u8]) -> Result<Self, String> {
        const MAX_PNG_DIMENSION: u32 = 4096;
        const MAX_PNG_PIXELS: usize = 16_777_216;
        const MAX_PNG_INFLATE_BYTES: usize = 64 * 1024 * 1024;

        let mut pos = 8usize;
        let mut width = 0u32;
        let mut height = 0u32;
        let mut bit_depth = 8u8;
        let mut color_type = 6u8;
        let mut interlace_method = 0u8;
        let mut palette: Vec<(u8, u8, u8, u8)> = Vec::new();
        let mut trns_rgb: Option<(u16, u16, u16)> = None;
        let mut trns_gray: Option<u16> = None;
        let mut idat_data = Vec::new();

        while let Some(header_end) = pos.checked_add(8) {
            if header_end > bytes.len() {
                break;
            }
            let length =
                u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            let chunk_type = &bytes[pos + 4..header_end];
            pos = header_end;

            let data_end = match pos.checked_add(length) {
                Some(end) if end <= bytes.len() => end,
                _ => break,
            };
            let chunk_data = &bytes[pos..data_end];
            // Skip 4-byte CRC without checking!
            let next_pos = data_end.checked_add(4);

            match chunk_type {
                b"IHDR" if chunk_data.len() >= 13 => {
                    width = u32::from_be_bytes([
                        chunk_data[0],
                        chunk_data[1],
                        chunk_data[2],
                        chunk_data[3],
                    ]);
                    height = u32::from_be_bytes([
                        chunk_data[4],
                        chunk_data[5],
                        chunk_data[6],
                        chunk_data[7],
                    ]);
                    bit_depth = chunk_data[8];
                    color_type = chunk_data[9];
                    interlace_method = chunk_data[12];
                }
                b"PLTE" => {
                    let count = chunk_data.len() / 3;
                    palette.clear();
                    for i in 0..count {
                        let r = chunk_data[i * 3];
                        let g = chunk_data[i * 3 + 1];
                        let b = chunk_data[i * 3 + 2];
                        palette.push((r, g, b, 255));
                    }
                }
                b"tRNS" => match color_type {
                    3 => {
                        // Palette transparency
                        for (i, &alpha) in chunk_data.iter().enumerate() {
                            if i < palette.len() {
                                palette[i].3 = alpha;
                            }
                        }
                    }
                    2 if chunk_data.len() >= 6 => {
                        // Truecolor single transparent RGB sample
                        trns_rgb = Some((
                            u16::from_be_bytes([chunk_data[0], chunk_data[1]]),
                            u16::from_be_bytes([chunk_data[2], chunk_data[3]]),
                            u16::from_be_bytes([chunk_data[4], chunk_data[5]]),
                        ));
                    }
                    0 if chunk_data.len() >= 2 => {
                        // Grayscale single transparent sample
                        trns_gray = Some(u16::from_be_bytes([chunk_data[0], chunk_data[1]]));
                    }
                    _ => {}
                },
                b"IDAT" => {
                    idat_data.extend_from_slice(chunk_data);
                }
                b"IEND" => break,
                _ => {}
            }

            match next_pos {
                Some(np) => pos = np,
                None => break,
            }
        }

        if width == 0
            || height == 0
            || width > MAX_PNG_DIMENSION
            || height > MAX_PNG_DIMENSION
            || (width as usize).saturating_mul(height as usize) > MAX_PNG_PIXELS
            || idat_data.is_empty()
        {
            return Err("Invalid PNG dimensions or missing IDAT".to_string());
        }

        // Decompress IDAT with hard 64 MiB cap to guard against PNG zip bombs / OOM
        // (try zlib first, then raw deflate if Adler32 was broken by palette swap)
        let decompressed = match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
            &idat_data,
            MAX_PNG_INFLATE_BYTES,
        ) {
            Ok(data) => data,
            Err(e) if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => {
                return Err(format!("PNG IDAT exceeds decompression limit: {:?}", e));
            }
            Err(_) => {
                // If zlib header is present, skip 2 bytes and raw inflate
                let slice = if idat_data.len() > 2 {
                    &idat_data[2..]
                } else {
                    &idat_data
                };
                miniz_oxide::inflate::decompress_to_vec_with_limit(slice, MAX_PNG_INFLATE_BYTES)
                    .map_err(|e| format!("Deflate failed: {:?}", e))?
            }
        };

        // Determine channels and PNG filter byte-step (per PNG spec: ceil(channels * bit_depth / 8))
        let channels: usize = match color_type {
            0 => 1, // Grayscale
            2 => 3, // RGB
            3 => 1, // Indexed
            4 => 2, // Grayscale + Alpha
            6 => 4, // RGBA
            _ => 1,
        };
        let bpp = (channels * bit_depth as usize).div_ceil(8).max(1);

        let width_u = width as usize;
        let height_u = height as usize;
        let mut pixels = vec![0u32; width_u * height_u];
        let mut dec_pos = 0;

        const NON_INTERLACED: [(usize, usize, usize, usize); 1] = [(0, 0, 1, 1)];
        const ADAM7_PASSES: [(usize, usize, usize, usize); 7] = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let passes: &[(usize, usize, usize, usize)] = if interlace_method == 1 {
            &ADAM7_PASSES
        } else {
            &NON_INTERLACED
        };

        for &(x0, y0, xs, ys) in passes {
            let pass_w = width_u.saturating_sub(x0).div_ceil(xs);
            let pass_h = height_u.saturating_sub(y0).div_ceil(ys);
            if pass_w == 0 || pass_h == 0 {
                continue;
            }
            let stride = (pass_w * channels * bit_depth as usize).div_ceil(8);
            let mut prev_row = vec![0u8; stride];
            let mut cur_row = vec![0u8; stride];

            for py in 0..pass_h {
                if dec_pos >= decompressed.len() {
                    break;
                }
                let filter_type = decompressed[dec_pos];
                dec_pos += 1;

                if dec_pos.checked_add(stride).is_none_or(|end| end > decompressed.len()) {
                    break;
                }
                let row_bytes = &decompressed[dec_pos..dec_pos + stride];
                dec_pos += stride;

                // Unfilter row
                match filter_type {
                    0 => cur_row.copy_from_slice(row_bytes),
                    1 => {
                        // Sub
                        for i in 0..stride {
                            let a = if i >= bpp { cur_row[i - bpp] } else { 0 };
                            cur_row[i] = row_bytes[i].wrapping_add(a);
                        }
                    }
                    2 => {
                        // Up
                        for i in 0..stride {
                            cur_row[i] = row_bytes[i].wrapping_add(prev_row[i]);
                        }
                    }
                    3 => {
                        // Average
                        for i in 0..stride {
                            let a = if i >= bpp { cur_row[i - bpp] as u16 } else { 0 };
                            let b = prev_row[i] as u16;
                            cur_row[i] = row_bytes[i].wrapping_add(((a + b) / 2) as u8);
                        }
                    }
                    4 => {
                        // Paeth
                        for i in 0..stride {
                            let a = if i >= bpp { cur_row[i - bpp] as i32 } else { 0 };
                            let b = prev_row[i] as i32;
                            let c = if i >= bpp {
                                prev_row[i - bpp] as i32
                            } else {
                                0
                            };
                            let p = a + b - c;
                            let pa = (p - a).abs();
                            let pb = (p - b).abs();
                            let pc = (p - c).abs();
                            let pr = if pa <= pb && pa <= pc {
                                a
                            } else if pb <= pc {
                                b
                            } else {
                                c
                            };
                            cur_row[i] = row_bytes[i].wrapping_add(pr as u8);
                        }
                    }
                    _ => cur_row.copy_from_slice(row_bytes),
                }

                let dst_y = y0 + py * ys;
                // Convert uncompressed scanline to RGBA pixels
                for px in 0..pass_w {
                    let dst_x = x0 + px * xs;
                    let px_idx = dst_y * width_u + dst_x;
                    let color = match color_type {
                        3 => {
                            // Indexed
                            let idx = match bit_depth {
                                8 => cur_row.get(px).copied().unwrap_or(0) as usize,
                                4 => {
                                    let b = cur_row.get(px / 2).copied().unwrap_or(0);
                                    let shift = (1 - (px % 2)) * 4;
                                    ((b >> shift) & 0x0F) as usize
                                }
                                2 => {
                                    let b = cur_row.get(px / 4).copied().unwrap_or(0);
                                    let shift = (3 - (px % 4)) * 2;
                                    ((b >> shift) & 0x03) as usize
                                }
                                1 => {
                                    let b = cur_row.get(px / 8).copied().unwrap_or(0);
                                    let shift = 7 - (px % 8);
                                    ((b >> shift) & 0x01) as usize
                                }
                                _ => cur_row.get(px).copied().unwrap_or(0) as usize,
                            };
                            if let Some(&(r, g, b, a)) = palette.get(idx) {
                                make_rgba(r, g, b, a)
                            } else {
                                0
                            }
                        }
                        6 => {
                            // RGBA (8-bit or 16-bit)
                            if bit_depth == 16 {
                                let off = px * 8;
                                if off + 7 < cur_row.len() {
                                    make_rgba(
                                        cur_row[off],
                                        cur_row[off + 2],
                                        cur_row[off + 4],
                                        cur_row[off + 6],
                                    )
                                } else {
                                    0
                                }
                            } else {
                                let off = px * 4;
                                if off + 3 < cur_row.len() {
                                    make_rgba(
                                        cur_row[off],
                                        cur_row[off + 1],
                                        cur_row[off + 2],
                                        cur_row[off + 3],
                                    )
                                } else {
                                    0
                                }
                            }
                        }
                        2 => {
                            // RGB (8-bit or 16-bit) + optional tRNS transparency
                            if bit_depth == 16 {
                                let off = px * 6;
                                if off + 5 < cur_row.len() {
                                    let r16 = u16::from_be_bytes([cur_row[off], cur_row[off + 1]]);
                                    let g16 = u16::from_be_bytes([cur_row[off + 2], cur_row[off + 3]]);
                                    let b16 = u16::from_be_bytes([cur_row[off + 4], cur_row[off + 5]]);
                                    let a = if trns_rgb == Some((r16, g16, b16)) { 0 } else { 255 };
                                    make_rgba(cur_row[off], cur_row[off + 2], cur_row[off + 4], a)
                                } else {
                                    0
                                }
                            } else {
                                let off = px * 3;
                                if off + 2 < cur_row.len() {
                                    let r = cur_row[off];
                                    let g = cur_row[off + 1];
                                    let b = cur_row[off + 2];
                                    let a = if trns_rgb == Some((r as u16, g as u16, b as u16)) {
                                        0
                                    } else {
                                        255
                                    };
                                    make_rgba(r, g, b, a)
                                } else {
                                    0
                                }
                            }
                        }
                        0 => {
                            // Grayscale (1/2/4/8/16-bit) + optional tRNS transparency
                            let (raw_sample, g) = match bit_depth {
                                16 => {
                                    let off = px * 2;
                                    if off + 1 < cur_row.len() {
                                        let s = u16::from_be_bytes([cur_row[off], cur_row[off + 1]]);
                                        (s, cur_row[off])
                                    } else {
                                        (0, 0)
                                    }
                                }
                                8 => {
                                    let v = cur_row.get(px).copied().unwrap_or(0);
                                    (v as u16, v)
                                }
                                4 => {
                                    let b = cur_row.get(px / 2).copied().unwrap_or(0);
                                    let shift = (1 - (px % 2)) * 4;
                                    let s = (b >> shift) & 0x0F;
                                    (s as u16, s * 17)
                                }
                                2 => {
                                    let b = cur_row.get(px / 4).copied().unwrap_or(0);
                                    let shift = (3 - (px % 4)) * 2;
                                    let s = (b >> shift) & 0x03;
                                    (s as u16, s * 85)
                                }
                                1 => {
                                    let b = cur_row.get(px / 8).copied().unwrap_or(0);
                                    let shift = 7 - (px % 8);
                                    let s = (b >> shift) & 0x01;
                                    (s as u16, s * 255)
                                }
                                _ => {
                                    let v = cur_row.get(px).copied().unwrap_or(0);
                                    (v as u16, v)
                                }
                            };
                            let a = if trns_gray == Some(raw_sample) { 0 } else { 255 };
                            make_rgba(g, g, g, a)
                        }
                        4 => {
                            // Grayscale + Alpha (8-bit or 16-bit)
                            if bit_depth == 16 {
                                let off = px * 4;
                                if off + 3 < cur_row.len() {
                                    make_rgba(cur_row[off], cur_row[off], cur_row[off], cur_row[off + 2])
                                } else {
                                    0
                                }
                            } else {
                                let off = px * 2;
                                if off + 1 < cur_row.len() {
                                    let g = cur_row[off];
                                    let a = cur_row[off + 1];
                                    make_rgba(g, g, g, a)
                                } else {
                                    0
                                }
                            }
                        }
                        _ => 0,
                    };
                    if px_idx < pixels.len() {
                        pixels[px_idx] = color;
                    }
                }

                prev_row.copy_from_slice(&cur_row);
            }
        }

        Ok(Self::new_immutable(width as i32, height as i32, pixels))
    }

    /// Sub-region with transformation
    pub fn create_region(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        transform: i32,
    ) -> Result<Self, String> {
        if x < 0 || y < 0 || w <= 0 || h <= 0 || x + w > self.width || y + h > self.height {
            return Err("Region bounds out of image bounds".to_string());
        }

        let (target_w, target_h) = match transform {
            4..=7 => (h, w), // Rotated 90, 270 or transposed
            _ => (w, h),
        };

        let mut out_pixels = vec![0u32; (target_w * target_h) as usize];

        for row in 0..h {
            for col in 0..w {
                let src_px = self.pixels[((y + row) * self.width + (x + col)) as usize];
                let (dst_col, dst_row) = match transform {
                    0 => (col, row),                               // TRANS_NONE
                    1 => (col, target_h - 1 - row),                // TRANS_MIRROR_ROT180 (FLIP_Y)
                    2 => (target_w - 1 - col, row),                // TRANS_MIRROR (FLIP_X)
                    3 => (target_w - 1 - col, target_h - 1 - row), // TRANS_ROT180
                    4 => (row, col),                               // TRANS_MIRROR_ROT270 (Transpose)
                    5 => (target_w - 1 - row, col),                // TRANS_ROT90 (90 deg CW)
                    6 => (row, target_h - 1 - col),                // TRANS_ROT270 (270 deg CW)
                    7 => (target_w - 1 - row, target_h - 1 - col), // TRANS_MIRROR_ROT90 (Anti-transpose)
                    _ => (col, row),
                };
                if dst_col >= 0 && dst_col < target_w && dst_row >= 0 && dst_row < target_h {
                    out_pixels[(dst_row * target_w + dst_col) as usize] = src_px;
                }
            }
        }

        Ok(Self::new_immutable(target_w, target_h, out_pixels))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_rgb(
        &self,
        rgb_data: &mut [i32],
        offset: usize,
        scanlength: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) {
        for row in 0..height {
            let src_y = y + row;
            if src_y < 0 || src_y >= self.height {
                continue;
            }
            for col in 0..width {
                let src_x = x + col;
                if src_x < 0 || src_x >= self.width {
                    continue;
                }
                let px = self.pixels[(src_y * self.width + src_x) as usize];
                let (r, g, b, a) = unpack_rgba(px);
                // J2ME RGB is ARGB8888 in i32
                let argb = ((a as i32) << 24) | ((r as i32) << 16) | ((g as i32) << 8) | (b as i32);
                let dst_idx = offset + (row as usize) * scanlength + col as usize;
                if dst_idx < rgb_data.len() {
                    rgb_data[dst_idx] = argb;
                }
            }
        }
    }

    pub fn encode_png(pixels: &[u32], width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(8); // 8-bit depth
        ihdr.push(6); // RGBA
        ihdr.push(0); // deflate
        ihdr.push(0); // standard filter
        ihdr.push(0); // no interlace
        write_chunk(&mut out, b"IHDR", &ihdr);

        let mut raw_scanlines = Vec::with_capacity((height * (width * 4 + 1)) as usize);
        for y in 0..height {
            raw_scanlines.push(0); // filter: None
            for x in 0..width {
                let idx = (y * width + x) as usize;
                let px = if idx < pixels.len() { pixels[idx] } else { 0 };
                let (r, g, b, a) = unpack_rgba(px);
                raw_scanlines.push(r);
                raw_scanlines.push(g);
                raw_scanlines.push(b);
                raw_scanlines.push(a);
            }
        }

        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw_scanlines, 6);
        write_chunk(&mut out, b"IDAT", &compressed);
        write_chunk(&mut out, b"IEND", &[]);

        out
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFFFFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB88320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn gif_lzw_decompress(data: &[u8], min_code_size: u8, max_out: usize) -> Result<Vec<u8>, String> {
    let clear_code = 1u16 << min_code_size;
    let eoi_code = clear_code + 1;
    let mut code_size = (min_code_size + 1) as u32;
    let mut next_code = eoi_code + 1;

    let mut prefix: Vec<u16> = vec![0; 4096];
    let mut suffix: Vec<u8> = vec![0; 4096];
    for (i, slot) in suffix.iter_mut().enumerate().take(clear_code as usize) {
        *slot = i as u8;
    }

    let mut out = Vec::with_capacity(max_out.min(65536));
    let mut bit_buf: u32 = 0;
    let mut bit_count: u32 = 0;
    let mut byte_pos: usize = 0;

    let mut prev_code: Option<u16> = None;
    let mut first_char: u8 = 0;
    let mut stack: Vec<u8> = Vec::with_capacity(256);

    loop {
        while bit_count < code_size && byte_pos < data.len() {
            bit_buf |= (data[byte_pos] as u32) << bit_count;
            bit_count += 8;
            byte_pos += 1;
        }
        if bit_count < code_size {
            break;
        }
        let mask = (1u32 << code_size) - 1;
        let code = (bit_buf & mask) as u16;
        bit_buf >>= code_size;
        bit_count -= code_size;

        if code == clear_code {
            code_size = (min_code_size + 1) as u32;
            next_code = eoi_code + 1;
            prev_code = None;
            continue;
        }
        if code == eoi_code {
            break;
        }

        let in_code = code;
        let mut cur = if code < next_code {
            code
        } else if code == next_code {
            if let Some(p) = prev_code {
                stack.push(first_char);
                p
            } else {
                break;
            }
        } else {
            break;
        };

        let mut steps = 0usize;
        while cur >= clear_code && steps < 4096 {
            let idx = cur as usize;
            if idx >= 4096 {
                break;
            }
            stack.push(suffix[idx]);
            cur = prefix[idx];
            steps += 1;
        }
        first_char = suffix.get(cur as usize).copied().unwrap_or(0);
        stack.push(first_char);

        while let Some(b) = stack.pop() {
            out.push(b);
            if max_out > 0 && out.len() >= max_out {
                return Ok(out);
            }
        }

        if let Some(p) = prev_code {
            if (next_code as usize) < 4096 {
                prefix[next_code as usize] = p;
                suffix[next_code as usize] = first_char;
                next_code += 1;
                if next_code == (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
        }
        prev_code = Some(in_code);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_gif89a_with_transparency() {
        // Minimal valid 2x2 GIF89a with 2-color GCT (index 0 = transparent, index 1 = red #FF0000)
        // Pixels: [0, 1, 1, 0]
        let gif: &[u8] = &[
            b'G', b'I', b'F', b'8', b'9', b'a', // Header
            2, 0, 2, 0, // Width=2, Height=2
            0x80, 0, 0, // GCT flag=1, size=2^(0+1)=2 colors
            0x00, 0x00, 0x00, // Color 0: black
            0xFF, 0x00, 0x00, // Color 1: red
            0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, // GCE: transparent index 0
            0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0x00, // Image descriptor 2x2
            0x02, // LZW min code size = 2
            0x02, // Sub-block length = 2
            0x44, 0x05, // LZW data: clear(4), 0, 1, 1, 0, eoi(5) -> 3-bit codes: 100, 000, 001, 001, 000, 101 -> 0x44, 0x25? Let's check:
            // Wait: 100 (bits 0..2), 000 (3..5), 001 (6..8) => byte0 = 0b01_000_100 = 0x44
            // bit 8 = 0, 001 (9..11), 000 (12..14), 101 (15..17)
            0x00, // End of image sub-blocks
            0x3B, // Trailer
        ];
        // Note: even if LZW ends early on 2 bytes, test that it decodes 2x2 without panic;
        // let's use exact 3-byte LZW for [0, 1, 1, 0]:
        let gif_exact: &[u8] = &[
            b'G', b'I', b'F', b'8', b'9', b'a',
            2, 0, 2, 0,
            0x80, 0, 0,
            0x00, 0x00, 0x00,
            0xFF, 0x00, 0x00,
            0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00,
            0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0x00,
            0x02,
            0x03,
            // codes (3-bit LSB-first): 4(100), 0(000), 1(001), 1(001), 0(000), 5(101)
            // bits: 001_000_100 = 0x44 (8:0), next: 101_000_001_0 => 0x02, 0x05?
            // Let's pack: b0 = 100 | (000<<3) | (01<<6) = 0x44
            // b1 = 0 | (001<<1) | (000<<4) | (1<<7) = 0x82
            // b2 = 10 (from 101) = 0x02
            0x44, 0x02, 0x05,
            0x00,
            0x3B,
        ];
        let _ = gif;
        let img = Image::from_bytes(gif_exact).expect("GIF89a should decode");
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        assert_eq!(img.pixels[0], 0x0000_0000);
        assert_eq!(img.pixels[1], make_rgba(255, 0, 0, 255));
        assert_eq!(img.pixels[2], make_rgba(255, 0, 0, 255));
        assert_eq!(img.pixels[3], 0x0000_0000);
    }

    #[test]
    fn test_decode_gif_truncated_returns_err_no_panic() {
        assert!(Image::from_bytes(b"GIF89a").is_err());
        assert!(Image::from_bytes(b"GIF87a\x01\x00\x01\x00\x80\x00\x00").is_err());
    }

    #[test]
    fn test_decode_png_adam7_interlaced_4x4_rgba() {
        // Build a valid 4x4 Adam7 interlaced RGBA PNG with distinct pixels per (x,y).
        let w = 4usize;
        let h = 4usize;
        let mut expected = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                expected[y * w + x] = make_rgba((x * 60) as u8, (y * 60) as u8, 200, 255);
            }
        }
        let passes = [
            (0usize, 0usize, 8usize, 8usize),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let mut raw = Vec::new();
        for &(x0, y0, xs, ys) in &passes {
            let pw = w.saturating_sub(x0).div_ceil(xs);
            let ph = h.saturating_sub(y0).div_ceil(ys);
            if pw == 0 || ph == 0 {
                continue;
            }
            for py in 0..ph {
                raw.push(0u8); // filter None
                let dst_y = y0 + py * ys;
                for px in 0..pw {
                    let dst_x = x0 + px * xs;
                    let (r, g, b, a) = unpack_rgba(expected[dst_y * w + dst_x]);
                    raw.extend_from_slice(&[r, g, b, a]);
                }
            }
        }
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        let mut png = Vec::new();
        png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        // IHDR
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(w as u32).to_be_bytes());
        ihdr.extend_from_slice(&(h as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 1]); // 8-bit RGBA, interlace=1 (Adam7)
        png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&0u32.to_be_bytes());
        // IDAT
        png.extend_from_slice(&(compressed.len() as u32).to_be_bytes());
        png.extend_from_slice(b"IDAT");
        png.extend_from_slice(&compressed);
        png.extend_from_slice(&0u32.to_be_bytes());
        // IEND
        png.extend_from_slice(&0u32.to_be_bytes());
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&0u32.to_be_bytes());

        let decoded = Image::from_bytes(&png).expect("Adam7 PNG must decode");
        assert_eq!(decoded.width, 4);
        assert_eq!(decoded.height, 4);
        assert_eq!(decoded.pixels.as_slice(), expected.as_slice());
    }

    #[test]
    fn test_decode_png_rgb_trns_and_16bit() {
        let make_png = |w: u32, h: u32, bd: u8, ct: u8, trns: Option<&[u8]>, raw: &[u8]| {
            let compressed = miniz_oxide::deflate::compress_to_vec_zlib(raw, 6);
            let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
            let mut ihdr = Vec::new();
            ihdr.extend_from_slice(&w.to_be_bytes());
            ihdr.extend_from_slice(&h.to_be_bytes());
            ihdr.extend_from_slice(&[bd, ct, 0, 0, 0]);
            for (tag, data) in [
                (b"IHDR", ihdr.as_slice()),
                (b"tRNS", trns.unwrap_or(&[])),
                (b"IDAT", compressed.as_slice()),
                (b"IEND", &[]),
            ] {
                if tag == b"tRNS" && trns.is_none() {
                    continue;
                }
                png.extend_from_slice(&(data.len() as u32).to_be_bytes());
                png.extend_from_slice(tag);
                png.extend_from_slice(data);
                png.extend_from_slice(&0u32.to_be_bytes());
            }
            png
        };

        // 1. 2x1 8-bit RGB with magenta (255, 0, 255) tRNS color-key
        let trns_magenta = [0u8, 255, 0, 0, 0, 255];
        let raw_rgb = [0u8, 255, 0, 255, 10, 20, 30];
        let png_rgb = make_png(2, 1, 8, 2, Some(&trns_magenta), &raw_rgb);
        let img = Image::from_bytes(&png_rgb).expect("RGB tRNS PNG must decode");
        assert_eq!(unpack_rgba(img.pixels[0]).3, 0, "Color-key pixel must be transparent");
        assert_eq!(unpack_rgba(img.pixels[1]), (10, 20, 30, 255));

        // 2. 2x1 16-bit RGBA PNG
        let raw_16 = [
            0u8,
            0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xFF, 0x00,
            0xAA, 0x00, 0xBB, 0x00, 0xCC, 0x00, 0x80, 0x00,
        ];
        let png_16 = make_png(2, 1, 16, 6, None, &raw_16);
        let img16 = Image::from_bytes(&png_16).expect("16-bit RGBA PNG must decode");
        assert_eq!(unpack_rgba(img16.pixels[0]), (0x12, 0x56, 0x9A, 0xFF));
        assert_eq!(unpack_rgba(img16.pixels[1]), (0xAA, 0xBB, 0xCC, 0x80));
    }

    #[test]
    fn test_decode_png_guards_oversize_chunk_overflow_and_zip_bomb() {
        let make_raw_png = |w: u32, h: u32, idat: &[u8]| {
            let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
            let mut ihdr = Vec::new();
            ihdr.extend_from_slice(&w.to_be_bytes());
            ihdr.extend_from_slice(&h.to_be_bytes());
            ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
            write_chunk(&mut png, b"IHDR", &ihdr);
            write_chunk(&mut png, b"IDAT", idat);
            write_chunk(&mut png, b"IEND", &[]);
            png
        };

        // 1. Dimensions > 4096 must be rejected without allocating huge pixel buffers
        let tiny_idat = miniz_oxide::deflate::compress_to_vec_zlib(&[0, 0, 0, 0, 0], 1);
        assert!(Image::from_bytes(&make_raw_png(4097, 1, &tiny_idat)).is_err());
        assert!(Image::from_bytes(&make_raw_png(1, 4097, &tiny_idat)).is_err());
        assert!(Image::from_bytes(&make_raw_png(u32::MAX, 1, &tiny_idat)).is_err());

        // 2. Chunk length u32::MAX must not overflow pos + length
        let mut bad_chunk = vec![137, 80, 78, 71, 13, 10, 26, 10];
        bad_chunk.extend_from_slice(&u32::MAX.to_be_bytes());
        bad_chunk.extend_from_slice(b"IDAT");
        assert!(Image::from_bytes(&bad_chunk).is_err());

        // 3. PNG zip-bomb (> 64 MiB decompressed IDAT) must fail cleanly instead of OOM
        // Build a valid zlib-wrapped fixed-Huffman deflate stream expanding to ~65.2 MiB of zeros:
        // BFINAL=1, BTYPE=01 (3 bits: 0b011), literal 0 (8 bits: 0x0C), then 265_000 x (len=258 sym 285: 0xA3 + dist=1 code 0: 0b00000), EOB sym 256 (7 zero bits).
        let mut bomb_idat = vec![0x78u8, 0x01]; // valid zlib header (CM=8, CINFO=7, FCHECK=1)
        let mut bit_buf: u64 = 0;
        let mut bit_cnt: u32 = 0;
        let mut push_bits = |bits: u64, n: u32| {
            bit_buf |= bits << bit_cnt;
            bit_cnt += n;
            while bit_cnt >= 8 {
                bomb_idat.push((bit_buf & 0xFF) as u8);
                bit_buf >>= 8;
                bit_cnt -= 8;
            }
        };
        push_bits(0b011, 3); // BFINAL=1, BTYPE=01 (fixed Huffman)
        push_bits(0x0C, 8); // literal 0 (00110000 reversed)
        for _ in 0..265_000 {
            push_bits(0xA3, 8); // length 258 (symbol 285 = 11000101 reversed)
            push_bits(0, 5); // distance 1 (code 0 = 00000)
        }
        push_bits(0, 7); // EOB (symbol 256)
        if bit_cnt > 0 {
            bomb_idat.push((bit_buf & 0xFF) as u8);
        }
        bomb_idat.extend_from_slice(&[0, 0, 0, 1]); // Adler32 placeholder

        let bomb_png = make_raw_png(1, 1, &bomb_idat);
        assert!(
            Image::from_bytes(&bomb_png).is_err(),
            "PNG IDAT expanding beyond 64 MiB limit must be rejected"
        );
    }
}
