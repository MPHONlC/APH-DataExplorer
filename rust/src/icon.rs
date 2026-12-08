fn rounded_rect(x: f32, y: f32, rx: f32, ry: f32, w: f32, h: f32, r: f32) -> bool {
    let cx = rx + w / 2.0;
    let cy = ry + h / 2.0;
    let qx = (x - cx).abs() - (w / 2.0 - r);
    let qy = (y - cy).abs() - (h / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r <= 0.0
}

fn rounded_rect_dist(x: f32, y: f32, rx: f32, ry: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = rx + w / 2.0;
    let cy = ry + h / 2.0;
    let qx = (x - cx).abs() - (w / 2.0 - r);
    let qy = (y - cy).abs() - (h / 2.0 - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

fn segment_dist(x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (px, py) = (x - ax, y - ay);
    let (dx, dy) = (bx - ax, by - ay);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt()
}

fn sample(x: f32, y: f32, accent: [f32; 3]) -> [f32; 4] {
    let tile = [11.0, 13.0, 16.0];
    let edge = [43.0, 48.0, 56.0];
    let bar = [74.0, 81.0, 91.0];
    let mut c: Option<[f32; 3]> = None;
    let d = rounded_rect_dist(x, y, 8.0, 8.0, 240.0, 240.0, 54.0);
    if d <= 1.5 {
        c = Some(if d >= -1.5 { edge } else { tile });
    }
    for (by, bw) in [(52.0, 116.0), (84.0, 140.0), (116.0, 106.0), (148.0, 76.0)] {
        if rounded_rect(x, y, 44.0, by, bw, 16.0, 8.0) {
            c = Some(bar);
        }
    }
    let r = ((x - 150.0).powi(2) + (y - 150.0).powi(2)).sqrt();
    if r <= 40.0 {
        c = Some(tile);
        for (by, bw) in [(116.0, 160.0), (148.0, 126.0)] {
            if rounded_rect(x, y, 44.0, by, bw, 16.0, 8.0) {
                c = Some(accent);
            }
        }
    }
    if (r - 48.0).abs() <= 8.0 || segment_dist(x, y, 190.0, 190.0, 220.0, 220.0) <= 12.0 {
        c = Some(accent);
    }
    match c {
        Some([r, g, b]) => [r, g, b, 255.0],
        None => [0.0, 0.0, 0.0, 0.0],
    }
}

pub fn draw(size: u32, accent: [u8; 3]) -> Vec<u8> {
    let a = [accent[0] as f32, accent[1] as f32, accent[2] as f32];
    let scale = 256.0 / size as f32;
    let n = 4;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..n {
                for sx in 0..n {
                    let x = (px as f32 + (sx as f32 + 0.5) / n as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / n as f32) * scale;
                    let s = sample(x, y, a);
                    acc[0] += s[0] * s[3];
                    acc[1] += s[1] * s[3];
                    acc[2] += s[2] * s[3];
                    acc[3] += s[3];
                }
            }
            if acc[3] > 0.0 {
                out.extend_from_slice(&[
                    (acc[0] / acc[3]).round() as u8,
                    (acc[1] / acc[3]).round() as u8,
                    (acc[2] / acc[3]).round() as u8,
                    (acc[3] / (n * n) as f32).round() as u8,
                ]);
            } else {
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    out
}

pub fn write_png(path: &std::path::Path, size: u32, accent: [u8; 3]) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(size, size, draw(size, accent)).ok_or("bad icon buffer")?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    img.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())
}
