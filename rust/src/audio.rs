use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::engine;

const MAX_SECONDS: u64 = 3600;
const CHUNK_FRAMES: usize = 2048;
const LEAD: Duration = Duration::from_millis(180);

pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

impl Pcm {
    pub fn frames(&self) -> u64 {
        (self.samples.len() / self.channels.max(1) as usize) as u64
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate.max(1) as f64
    }
}

pub fn decode(path: &Path) -> Result<Pcm, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("no audio track")?;
    let track_id = track.id;
    let mut rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(2);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let mut samples: Vec<i16> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => {
                if samples.is_empty() {
                    return Err(e.to_string());
                }
                break;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                rate = spec.rate;
                channels = spec.channels.count() as u16;
                let mut buf = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(buf.samples());
                if samples.len() as u64 > MAX_SECONDS * rate as u64 * channels as u64 {
                    break;
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => {
                if samples.is_empty() {
                    return Err(e.to_string());
                }
                break;
            }
        }
    }
    if samples.is_empty() || channels == 0 {
        return Err("the file holds no sound".into());
    }
    Ok(Pcm { rate, channels, samples })
}

#[derive(Clone, PartialEq)]
pub struct Sink {
    pub name: String,
    pub description: String,
}

pub fn sinks() -> Vec<Sink> {
    let Ok(out) = Command::new("pactl").arg("list").arg("sinks").env("LC_ALL", "C").stderr(Stdio::null()).output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut list = Vec::new();
    let mut name = String::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("Name:") {
            name = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Description:") {
            if !name.is_empty() {
                list.push(Sink { name: std::mem::take(&mut name), description: v.trim().to_string() });
            }
        }
    }
    list
}

pub fn default_sink() -> Option<String> {
    let out = Command::new("pactl").arg("get-default-sink").stderr(Stdio::null()).output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

pub fn has_player() -> bool {
    engine::which("pw-cat").is_some() || engine::which("paplay").is_some() || engine::which("aplay").is_some()
}

fn output_command(pcm: &Pcm, device: &str) -> Option<Command> {
    if let Some(pw) = engine::which("pw-cat") {
        let mut c = Command::new(pw);
        c.args(["--playback", "--rate", &pcm.rate.to_string(), "--channels", &pcm.channels.to_string(), "--format", "s16"]);
        if !device.is_empty() {
            c.args(["--target", device]);
        }
        c.arg("-");
        return Some(c);
    }
    if let Some(pa) = engine::which("paplay") {
        let mut c = Command::new(pa);
        c.args(["--raw", &format!("--rate={}", pcm.rate), &format!("--channels={}", pcm.channels), "--format=s16le"]);
        if !device.is_empty() {
            c.arg(format!("--device={device}"));
        }
        return Some(c);
    }
    let ap = engine::which("aplay")?;
    let mut c = Command::new(ap);
    c.args(["-q", "-t", "raw", "-f", "S16_LE", "-r", &pcm.rate.to_string(), "-c", &pcm.channels.to_string(), "-"]);
    Some(c)
}

struct Shared {
    position: AtomicU64,
    playing: AtomicBool,
    volume: AtomicU32,
    generation: AtomicU64,
    error: Mutex<Option<String>>,
    clock: Mutex<Option<(Instant, u64)>>,
}

pub struct Player {
    pub path: Option<PathBuf>,
    pcm: Option<Arc<Pcm>>,
    shared: Arc<Shared>,
    pub device: String,
}

impl Player {
    pub fn new(volume: u32, device: String) -> Self {
        Player {
            path: None,
            pcm: None,
            shared: Arc::new(Shared {
                position: AtomicU64::new(0),
                playing: AtomicBool::new(false),
                volume: AtomicU32::new(volume.min(100)),
                generation: AtomicU64::new(0),
                error: Mutex::new(None),
                clock: Mutex::new(None),
            }),
            device,
        }
    }

    pub fn set(&mut self, path: PathBuf, pcm: Pcm) {
        self.stop();
        self.path = Some(path);
        self.pcm = Some(Arc::new(pcm));
    }

    pub fn clear(&mut self) {
        self.stop();
        self.path = None;
        self.pcm = None;
    }

    pub fn loaded(&self) -> bool {
        self.pcm.is_some()
    }

    pub fn duration(&self) -> f64 {
        self.pcm.as_ref().map(|p| p.seconds()).unwrap_or(0.0)
    }

    pub fn playing(&self) -> bool {
        self.shared.playing.load(Ordering::SeqCst)
    }

    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }

    pub fn position(&self) -> f64 {
        let Some(pcm) = &self.pcm else { return 0.0 };
        let written = self.shared.position.load(Ordering::SeqCst);
        let frames = if self.playing() {
            match self.shared.clock.lock().ok().and_then(|c| *c) {
                Some((t, start)) => (start + (t.elapsed().as_secs_f64() * pcm.rate as f64) as u64).min(written),
                None => written,
            }
        } else {
            written
        };
        frames as f64 / pcm.rate.max(1) as f64
    }

    pub fn set_volume(&self, v: u32) {
        self.shared.volume.store(v.min(100), Ordering::SeqCst);
    }

    fn halt(&self) {
        self.shared.generation.fetch_add(1, Ordering::SeqCst);
        self.shared.playing.store(false, Ordering::SeqCst);
    }

    pub fn pause(&mut self) {
        let at = (self.position() * self.pcm.as_ref().map(|p| p.rate).unwrap_or(1) as f64) as u64;
        self.halt();
        self.shared.position.store(at, Ordering::SeqCst);
    }

    pub fn stop(&mut self) {
        self.halt();
        self.shared.position.store(0, Ordering::SeqCst);
    }

    pub fn seek(&mut self, seconds: f64) {
        let Some(pcm) = self.pcm.clone() else { return };
        let was = self.playing();
        self.halt();
        let frame = ((seconds.max(0.0) * pcm.rate as f64) as u64).min(pcm.frames());
        self.shared.position.store(frame, Ordering::SeqCst);
        if was {
            self.play();
        }
    }

    pub fn play(&mut self) {
        let Some(pcm) = self.pcm.clone() else { return };
        if self.playing() {
            return;
        }
        if self.shared.position.load(Ordering::SeqCst) >= pcm.frames() {
            self.shared.position.store(0, Ordering::SeqCst);
        }
        if let Ok(mut e) = self.shared.error.lock() {
            *e = None;
        }
        let Some(mut cmd) = output_command(&pcm, &self.device) else {
            if let Ok(mut e) = self.shared.error.lock() {
                *e = Some("No PipeWire, PulseAudio or ALSA player was found.".into());
            }
            return;
        };
        let generation = self.shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.shared.playing.store(true, Ordering::SeqCst);
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    if let Ok(mut slot) = shared.error.lock() {
                        *slot = Some(format!("The sound player could not start: {e}"));
                    }
                    shared.playing.store(false, Ordering::SeqCst);
                    return;
                }
            };
            let Some(mut stdin) = child.stdin.take() else { return };
            let ch = pcm.channels as usize;
            let total = pcm.frames();
            let start_frame = shared.position.load(Ordering::SeqCst);
            let started = Instant::now();
            if let Ok(mut c) = shared.clock.lock() {
                *c = Some((started, start_frame));
            }
            let mut frame = start_frame;
            let mut bytes = Vec::with_capacity(CHUNK_FRAMES * ch * 2);
            let mut failed = false;
            while frame < total && shared.generation.load(Ordering::SeqCst) == generation {
                let ahead = (frame - start_frame) as f64 / pcm.rate as f64 - started.elapsed().as_secs_f64();
                if ahead > LEAD.as_secs_f64() {
                    std::thread::sleep(Duration::from_millis(15));
                    continue;
                }
                let end = (frame + CHUNK_FRAMES as u64).min(total);
                let v = shared.volume.load(Ordering::SeqCst) as f32 / 100.0;
                let gain = v * v;
                bytes.clear();
                for s in &pcm.samples[frame as usize * ch..end as usize * ch] {
                    let x = (*s as f32 * gain).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                    bytes.extend_from_slice(&x.to_le_bytes());
                }
                if stdin.write_all(&bytes).is_err() {
                    failed = true;
                    break;
                }
                frame = end;
                shared.position.store(frame, Ordering::SeqCst);
            }
            let finished = frame >= total && shared.generation.load(Ordering::SeqCst) == generation;
            if finished {
                drop(stdin);
                let _ = child.wait();
            } else {
                let _ = child.kill();
                let _ = child.wait();
            }
            if failed {
                let mut text = String::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut err, &mut text);
                }
                if let Ok(mut slot) = shared.error.lock() {
                    *slot = Some(format!("This sound could not be played: {}", text.trim()));
                }
            }
            if shared.generation.load(Ordering::SeqCst) == generation {
                shared.playing.store(false, Ordering::SeqCst);
                if finished {
                    shared.position.store(total, Ordering::SeqCst);
                }
            }
        });
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.halt();
    }
}

pub fn fmt_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
