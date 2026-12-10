//! DCX (compressed container), BND4/BXF4 (file bundles), TPF (texture packs) and DDS.

use anyhow::{bail, Context, Result};
use std::path::Path;
use std::sync::OnceLock;

fn be32(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(d.get(o..o + 4).context("truncated")?.try_into()?))
}
fn le32(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("truncated")?.try_into()?))
}
fn le64(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("truncated")?.try_into()?))
}

// ---------------------------------------------------------------- DCX

type OodleDecompress = unsafe extern "system" fn(
    *const u8, isize, *mut u8, isize, i32, i32, i32, *mut u8, isize, *const u8, *mut u8, *mut u8, isize, i32,
) -> isize;

static OODLE: OnceLock<Option<OodleDecompress>> = OnceLock::new();

/// Loads `oo2core_6_win64.dll`, which ships with the game. Inside the game it is
/// already loaded, so this just finds it.
pub fn init_oodle(game_dir: &Path) {
    OODLE.get_or_init(|| unsafe {
        use windows::core::{s, HSTRING};
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
        let module = GetModuleHandleW(&HSTRING::from("oo2core_6_win64.dll"))
            .or_else(|_| LoadLibraryW(&HSTRING::from(game_dir.join("oo2core_6_win64.dll").as_os_str())))
            .ok()?;
        let f = GetProcAddress(module, s!("OodleLZ_Decompress"))?;
        Some(std::mem::transmute::<_, OodleDecompress>(f))
    });
}

pub fn is_dcx(d: &[u8]) -> bool {
    d.starts_with(b"DCX\0")
}

pub fn decompress_dcx(d: &[u8]) -> Result<Vec<u8>> {
    if !is_dcx(d) {
        bail!("not a DCX file");
    }
    let raw_len = be32(d, 0x1C)? as usize;
    let comp_len = be32(d, 0x20)? as usize;
    let kind = d.get(0x28..0x2C).context("truncated DCX")?;
    let data = d.get(0x4C..0x4C + comp_len).context("truncated DCX data")?;
    match kind {
        b"KRAK" => {
            let f = OODLE.get().copied().flatten().context("Oodle (oo2core_6_win64.dll) not loaded")?;
            let mut out = vec![0u8; raw_len];
            let n = unsafe {
                f(data.as_ptr(), data.len() as isize, out.as_mut_ptr(), raw_len as isize, 1, 0, 0,
                  std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, 3)
            };
            if n as usize != raw_len {
                bail!("Oodle decompression failed ({n} of {raw_len} bytes)");
            }
            Ok(out)
        }
        b"ZSTD" => {
            use std::io::Read;
            let mut dec = ruzstd::StreamingDecoder::new(data).map_err(|e| anyhow::anyhow!("zstd: {e}"))?;
            let mut out = Vec::with_capacity(raw_len);
            dec.read_to_end(&mut out)?;
            Ok(out)
        }
        b"DFLT" => miniz_oxide::inflate::decompress_to_vec_zlib(data).map_err(|e| anyhow::anyhow!("deflate: {e:?}")),
        other => bail!("unsupported DCX type {:?}", String::from_utf8_lossy(other)),
    }
}

/// Decompresses if it's a DCX, otherwise returns the bytes as they are.
pub fn maybe_dcx(d: Vec<u8>) -> Result<Vec<u8>> {
    if is_dcx(&d) {
        decompress_dcx(&d)
    } else {
        Ok(d)
    }
}

// ---------------------------------------------------------------- BND4 / BXF4

#[derive(Debug, Clone)]
pub struct BndEntry {
    pub name: String,
    pub id: i32,
    pub offset: u64,
    pub size: u64,
}

/// Lists the entries of a BND4 or a BXF4 header (`.tpfbhd`). For BXF4 the offsets
/// point into the matching data file (`.tpfbdt`).
pub fn bnd4_entries(d: &[u8]) -> Result<Vec<BndEntry>> {
    if !(d.starts_with(b"BND4") || d.starts_with(b"BHF4")) {
        bail!("not a BND4/BHF4 file");
    }
    if d[0x09] != 0 {
        bail!("big-endian BND4 is not supported");
    }
    let count = le32(d, 0x0C)? as usize;
    let header_size = le64(d, 0x20)? as usize;
    let unicode = d[0x30] != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let h = 0x40 + i * header_size;
        let comp = le64(d, h + 8)?;
        let (offset, id, name_off) = match header_size {
            0x24 => (le32(d, h + 0x18)? as u64, le32(d, h + 0x1C)? as i32, le32(d, h + 0x20)? as usize),
            0x28 => (le64(d, h + 0x18)?, le32(d, h + 0x20)? as i32, le32(d, h + 0x24)? as usize),
            0x1C => (le32(d, h + 0x10)? as u64, le32(d, h + 0x14)? as i32, le32(d, h + 0x18)? as usize),
            0x20 => (le64(d, h + 0x10)?, le32(d, h + 0x18)? as i32, le32(d, h + 0x1C)? as usize),
            n => bail!("unsupported BND4 file header size {n:#x}"),
        };
        let name = if unicode {
            let mut w = Vec::new();
            let mut p = name_off;
            while p + 1 < d.len() {
                let c = u16::from_le_bytes([d[p], d[p + 1]]);
                if c == 0 {
                    break;
                }
                w.push(c);
                p += 2;
            }
            String::from_utf16_lossy(&w)
        } else {
            let end = d[name_off..].iter().position(|&b| b == 0).map_or(d.len(), |e| name_off + e);
            String::from_utf8_lossy(&d[name_off..end]).into_owned()
        };
        out.push(BndEntry { name, id, offset, size: comp });
    }
    Ok(out)
}

/// The file name part of a BND entry name like `N:\GR\data\...\MENU_ItemIcon_01234.tpf`.
pub fn base_name(name: &str) -> &str {
    name.rsplit(['\\', '/']).next().unwrap_or(name)
}

// ---------------------------------------------------------------- TPF

pub struct Texture {
    pub name: String,
    pub dds: Vec<u8>,
}

pub fn tpf_textures(d: &[u8]) -> Result<Vec<Texture>> {
    if !d.starts_with(b"TPF\0") {
        bail!("not a TPF file");
    }
    let count = le32(d, 0x08)? as usize;
    let utf16 = d[0x0E] == 1;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = 0x10 + i * 0x14;
        let off = le32(d, e)? as usize;
        let size = le32(d, e + 4)? as usize;
        let name_off = le32(d, e + 0x0C)? as usize;
        let name = if utf16 {
            let mut w = Vec::new();
            let mut p = name_off;
            while p + 1 < d.len() && (d[p] != 0 || d[p + 1] != 0) {
                w.push(u16::from_le_bytes([d[p], d[p + 1]]));
                p += 2;
            }
            String::from_utf16_lossy(&w)
        } else {
            let end = d[name_off..].iter().position(|&b| b == 0).map_or(d.len(), |x| name_off + x);
            String::from_utf8_lossy(&d[name_off..end]).into_owned()
        };
        let dds = maybe_dcx(d.get(off..off + size).context("TPF texture out of range")?.to_vec())?;
        out.push(Texture { name, dds });
    }
    Ok(out)
}

// ---------------------------------------------------------------- DDS

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA8, row by row.
    pub rgba: Vec<u8>,
}

/// Decodes the top mip level of a DDS texture.
pub fn decode_dds(d: &[u8]) -> Result<Image> {
    if !d.starts_with(b"DDS ") {
        bail!("not a DDS file");
    }
    let height = le32(d, 0x0C)? as usize;
    let width = le32(d, 0x10)? as usize;
    let pf_flags = le32(d, 0x50)?;
    let fourcc = d.get(0x54..0x58).context("truncated DDS")?;
    let (format, data_off) = if fourcc == b"DX10" { (le32(d, 0x80)?, 0x94) } else { (0, 0x80) };
    let data = d.get(data_off..).context("truncated DDS data")?;

    let mut px = vec![0u32; width * height];
    let r = match (fourcc, format) {
        (b"DXT1", _) | (_, 71) | (_, 72) => texture2ddecoder::decode_bc1(data, width, height, &mut px),
        (b"DXT3", _) | (_, 74) | (_, 75) => texture2ddecoder::decode_bc2(data, width, height, &mut px),
        (b"DXT5", _) | (_, 77) | (_, 78) => texture2ddecoder::decode_bc3(data, width, height, &mut px),
        (b"ATI1", _) | (b"BC4U", _) | (_, 80) => texture2ddecoder::decode_bc4(data, width, height, &mut px),
        (b"ATI2", _) | (b"BC5U", _) | (_, 83) => texture2ddecoder::decode_bc5(data, width, height, &mut px),
        (_, 98) | (_, 99) => texture2ddecoder::decode_bc7(data, width, height, &mut px),
        (_, 87) | (_, 91) => {
            // B8G8R8A8: already the decoder's pixel layout.
            for (i, c) in data.chunks_exact(4).take(width * height).enumerate() {
                px[i] = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            }
            Ok(())
        }
        (_, 28) | (_, 29) => {
            // R8G8B8A8
            for (i, c) in data.chunks_exact(4).take(width * height).enumerate() {
                px[i] = u32::from_le_bytes([c[2], c[1], c[0], c[3]]);
            }
            Ok(())
        }
        _ if fourcc == [0, 0, 0, 0] && pf_flags & 0x40 != 0 => {
            for (i, c) in data.chunks_exact(4).take(width * height).enumerate() {
                px[i] = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            }
            Ok(())
        }
        _ => bail!("unsupported DDS format {:?} / dxgi {format}", String::from_utf8_lossy(fourcc)),
    };
    r.map_err(|e| anyhow::anyhow!("decoding DDS: {e}"))?;

    // The decoder writes 0xAARRGGBB.
    let mut rgba = Vec::with_capacity(width * height * 4);
    for p in px {
        rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
    }
    Ok(Image { width: width as u32, height: height as u32, rgba })
}

pub fn write_png(img: &Image, path: &Path) -> Result<()> {
    let f = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&img.rgba)?;
    Ok(())
}

pub fn read_png(path: &Path) -> Result<Image> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    let mut reader = dec.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        bail!("{} is not an 8-bit RGBA PNG", path.display());
    }
    buf.truncate(info.buffer_size());
    Ok(Image { width: info.width, height: info.height, rgba: buf })
}

/// Box-filter downscale to `size` x `size`, averaging with premultiplied alpha so
/// transparent edges don't turn dark.
pub fn resize(img: &Image, size: u32) -> Image {
    let (sw, sh) = (img.width as usize, img.height as usize);
    let n = size as usize;
    let mut out = vec![0u8; n * n * 4];
    for y in 0..n {
        let (y0, y1) = (y * sh / n, ((y + 1) * sh / n).max(y * sh / n + 1));
        for x in 0..n {
            let (x0, x1) = (x * sw / n, ((x + 1) * sw / n).max(x * sw / n + 1));
            let mut acc = [0f32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = &img.rgba[(sy * sw + sx) * 4..][..4];
                    let a = p[3] as f32 / 255.0;
                    acc[0] += p[0] as f32 * a;
                    acc[1] += p[1] as f32 * a;
                    acc[2] += p[2] as f32 * a;
                    acc[3] += a;
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as f32;
            let o = &mut out[(y * n + x) * 4..][..4];
            if acc[3] > 0.0 {
                o[0] = (acc[0] / acc[3]).round() as u8;
                o[1] = (acc[1] / acc[3]).round() as u8;
                o[2] = (acc[2] / acc[3]).round() as u8;
            }
            o[3] = (acc[3] / count * 255.0).round() as u8;
        }
    }
    Image { width: size, height: size, rgba: out }
}

/// A dimmed greyscale copy, for items the player doesn't have yet.
pub fn greyed(img: &Image) -> Image {
    let mut rgba = img.rgba.clone();
    for p in rgba.chunks_exact_mut(4) {
        let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) * 0.5;
        p[0] = l as u8;
        p[1] = l as u8;
        p[2] = l as u8;
        p[3] = (p[3] as f32 * 0.7) as u8;
    }
    Image { width: img.width, height: img.height, rgba }
}
