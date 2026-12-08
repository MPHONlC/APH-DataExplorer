use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub format: String,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn bgra_to_rgba(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        let [b, g, r, a] = p.to_le_bytes();
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

type BlockDecoder = fn(&[u8], usize, usize, &mut [u32]) -> Result<(), &'static str>;

fn block(data: &[u8], w: u32, h: u32, bytes: usize, decode: BlockDecoder, name: &str) -> Result<Decoded, String> {
    let bw = w.div_ceil(4) as usize;
    let bh = h.div_ceil(4) as usize;
    let need = bw * bh * bytes;
    if data.len() < need {
        return Err(format!("{name}: the file is shorter than its header says ({} of {need} bytes)", data.len()));
    }
    let mut pixels = vec![0u32; (w as usize) * (h as usize)];
    decode(&data[..need], w as usize, h as usize, &mut pixels).map_err(|e| format!("{name}: {e}"))?;
    Ok(Decoded { width: w, height: h, rgba: bgra_to_rgba(&pixels), format: format!("DDS {name}") })
}

fn scale_channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    let v = (value & mask) >> shift;
    ((v as u64 * 255 + max as u64 / 2) / max as u64) as u8
}

fn masked(data: &[u8], w: u32, h: u32, bits: u32, masks: [u32; 4], flags: u32) -> Result<Decoded, String> {
    let bpp = (bits / 8) as usize;
    if bpp == 0 || bpp > 4 {
        return Err(format!("{bits}-bit pixels are not supported"));
    }
    let count = (w as usize) * (h as usize);
    if data.len() < count * bpp {
        return Err("the file is shorter than its header says".into());
    }
    let luminance = flags & 0x20000 != 0;
    let alpha_only = flags & 0x2 != 0 && masks[0] == 0 && masks[1] == 0 && masks[2] == 0;
    let has_alpha = flags & 0x1 != 0 || alpha_only;
    let mut out = Vec::with_capacity(count * 4);
    for i in 0..count {
        let raw = &data[i * bpp..i * bpp + bpp];
        let mut v = 0u32;
        for (k, b) in raw.iter().enumerate() {
            v |= (*b as u32) << (8 * k);
        }
        let a = if has_alpha { scale_channel(v, masks[3]) } else { 255 };
        if alpha_only {
            out.extend_from_slice(&[255, 255, 255, a]);
        } else if luminance {
            let l = scale_channel(v, masks[0]);
            out.extend_from_slice(&[l, l, l, a]);
        } else {
            out.extend_from_slice(&[scale_channel(v, masks[0]), scale_channel(v, masks[1]), scale_channel(v, masks[2]), a]);
        }
    }
    Ok(Decoded { width: w, height: h, rgba: out, format: format!("DDS {bits}-bit") })
}

pub fn decode_dds(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() < 128 || &bytes[..4] != b"DDS " {
        return Err("not a DDS file".into());
    }
    let h = u32_at(bytes, 12);
    let w = u32_at(bytes, 16);
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return Err(format!("odd size {w} x {h}"));
    }
    let flags = u32_at(bytes, 80);
    let fourcc = &bytes[84..88];
    let bits = u32_at(bytes, 88);
    let masks = [u32_at(bytes, 92), u32_at(bytes, 96), u32_at(bytes, 100), u32_at(bytes, 104)];
    use texture2ddecoder as t;
    if flags & 0x4 != 0 {
        if fourcc == b"DX10" {
            let dxgi = u32_at(bytes, 128);
            let data = &bytes[148.min(bytes.len())..];
            return match dxgi {
                70..=72 => block(data, w, h, 8, t::decode_bc1, "BC1"),
                73..=75 => block(data, w, h, 16, t::decode_bc2, "BC2"),
                76..=78 => block(data, w, h, 16, t::decode_bc3, "BC3"),
                79..=81 => block(data, w, h, 8, t::decode_bc4, "BC4"),
                82..=84 => block(data, w, h, 16, t::decode_bc5, "BC5"),
                94 | 95 => block(data, w, h, 16, t::decode_bc6_unsigned, "BC6H"),
                96 => block(data, w, h, 16, t::decode_bc6_signed, "BC6H"),
                97..=99 => block(data, w, h, 16, t::decode_bc7, "BC7"),
                27..=29 => masked(data, w, h, 32, [0xff, 0xff00, 0xff_0000, 0xff00_0000], 0x41),
                87 | 90 | 91 => masked(data, w, h, 32, [0xff_0000, 0xff00, 0xff, 0xff00_0000], 0x41),
                88 | 92 | 93 => masked(data, w, h, 32, [0xff_0000, 0xff00, 0xff, 0], 0x40),
                61 => masked(data, w, h, 8, [0xff, 0, 0, 0], 0x20000),
                65 => masked(data, w, h, 8, [0, 0, 0, 0xff], 0x2),
                49 => masked(data, w, h, 16, [0xff, 0xff00, 0, 0], 0x40),
                85 => masked(data, w, h, 16, [0xf800, 0x07e0, 0x001f, 0], 0x40),
                86 => masked(data, w, h, 16, [0x7c00, 0x03e0, 0x001f, 0x8000], 0x41),
                24 => masked(data, w, h, 32, [0x3ff, 0xffc00, 0x3ff0_0000, 0xc000_0000], 0x41),
                other => Err(format!("DXGI format {other} is not supported")),
            };
        }
        let data = &bytes[128..];
        return match fourcc {
            b"DXT1" => block(data, w, h, 8, t::decode_bc1, "DXT1"),
            b"DXT2" | b"DXT3" => block(data, w, h, 16, t::decode_bc2, "DXT3"),
            b"DXT4" | b"DXT5" => block(data, w, h, 16, t::decode_bc3, "DXT5"),
            b"ATI1" | b"BC4U" | b"BC4S" => block(data, w, h, 8, t::decode_bc4, "BC4"),
            b"ATI2" | b"BC5U" | b"BC5S" => block(data, w, h, 16, t::decode_bc5, "BC5"),
            other => Err(format!("FourCC {} is not supported", String::from_utf8_lossy(other).trim_matches('\0'))),
        };
    }
    masked(&bytes[128..], w, h, bits, masks, flags)
}

pub fn decode_xv4(bytes: &[u8]) -> Option<Result<Decoded, String>> {
    if !bytes.starts_with(b"xV4") {
        return None;
    }
    let at = bytes.windows(4).position(|w| w == b"DDS ")?;
    Some(decode_dds(&bytes[at..]).map(|mut d| {
        d.format = format!("XV4 texture ({})", d.format.trim_start_matches("DDS "));
        d
    }))
}

pub fn decode_bytes(bytes: &[u8], ext: &str) -> Result<Decoded, String> {
    if ext == "dds" || bytes.starts_with(b"DDS ") {
        return decode_dds(bytes);
    }
    let guessed = image::guess_format(bytes).ok();
    let format = guessed.or_else(|| image::ImageFormat::from_extension(ext)).ok_or_else(|| "unknown image format".to_string())?;
    let img = image::load_from_memory_with_format(bytes, format).map_err(|e| e.to_string())?;
    let rgba = img.to_rgba8();
    Ok(Decoded {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
        format: format!("{format:?} {:?}", img.color()).to_uppercase(),
    })
}

pub fn decode_path(path: &Path) -> Result<Decoded, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    decode_bytes(&bytes, &ext)
}

pub fn save_png(d: &Decoded, path: &Path) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(d.width, d.height, d.rgba.clone()).ok_or("bad image buffer")?;
    let tmp = path.with_extension("png.part");
    img.save_with_format(&tmp, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn convert_dds(path: &Path) -> Result<(), String> {
    let d = decode_path(path)?;
    save_png(&d, &path.with_extension("png"))
}

pub fn convert_many(paths: &[PathBuf], progress: &mut dyn FnMut(usize, usize)) -> Vec<(PathBuf, String)> {
    let total = paths.len();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let errors = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(16);
    let (tx, rx) = std::sync::mpsc::channel::<usize>();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let tx = tx.clone();
            let (next, done, errors) = (&next, &done, &errors);
            scope.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= total {
                    break;
                }
                if let Err(e) = convert_dds(&paths[i]) {
                    if let Ok(mut list) = errors.lock() {
                        list.push((paths[i].clone(), e));
                    }
                }
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = tx.send(n);
            });
        }
        drop(tx);
        for n in rx {
            progress(n, total);
        }
    });
    errors.into_inner().unwrap_or_default()
}

pub fn convert_tree(root: &Path, force: bool) -> (usize, usize, Vec<String>) {
    let mut todo = Vec::new();
    let mut skipped = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(p);
                continue;
            }
            if !p.to_string_lossy().to_lowercase().ends_with(".dds") {
                continue;
            }
            let png = p.with_extension("png");
            let newer = match (fs::metadata(&png).and_then(|m| m.modified()), fs::metadata(&p).and_then(|m| m.modified())) {
                (Ok(a), Ok(b)) => a >= b,
                _ => false,
            };
            if !force && newer {
                skipped += 1;
                continue;
            }
            todo.push(p);
        }
    }
    let errors = convert_many(&todo, &mut |_, _| {});
    let failed: Vec<String> = errors.iter().map(|(p, e)| format!("{}: {e}", p.display())).collect();
    (todo.len() - failed.len(), skipped, failed)
}
