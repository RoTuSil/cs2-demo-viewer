//! Writes a frag movie to a file: every picture is drawn at its own moment, however long that takes, and handed to ffmpeg together with the sound.
use crate::demo::Demo;
use crate::gfx::{Block, Defines, Program, Programs, Screen, Stream, Target};
use crate::movie::{Movie, ffmpeg, quiet};
use crate::sound::{Mixer, Sound};
use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub struct Film {
    pub movie: Movie, pub tables: Vec<Vec<f64>>, pub n: u64, pub all: u64, pub out: PathBuf, part: PathBuf, wave: PathBuf, pictures: Option<SyncSender<Vec<u8>>>, spare: Receiver<Vec<u8>>, ended: Arc<Mutex<Option<Result<(), String>>>>, stop: Arc<AtomicBool>, started: Instant,
    /// The graphics card turns colours into what films are stored in, brightness and two smaller pictures of colour: that is less than half as much to fetch and to pass on.
    yuv: [(Rc<Program>, Block, Target); 2], screen: Screen,
    pub one: Target, pub mid: Target, pub sum: Target, pub held: Target, pbo: [u32; 3], waiting: std::collections::VecDeque<u32>, pub sound: Sound, pub mixer: Mixer, samples: Vec<[f32; 2]>, track: Option<std::io::BufWriter<std::fs::File>>, heard: u64, pub of: String, closing: bool, /// What fills the gaps between moments, and how many moments have been drawn.
    pub blur: Option<crate::blur::Blur>, pub moments: u64,
}

fn args(list: &[&str]) -> Vec<String> { list.iter().map(|s| s.to_string()).collect() }
/// The fastest way to compress a film that works on this computer: the graphics card's own, or the processor.
fn encoder(f: &Path, quality: u8, size: [u32; 2]) -> Vec<String> {
    // Graphics cards make H.264 only up to 4096 dots a side; anything larger becomes H.265.
    let large = size.iter().any(|v| *v > 4096); let codec = if large { "hevc_nvenc" } else { "h264_nvenc" };
    let q = quality.min(2) as usize; let works = quiet(f).args(["-v", "error", "-f", "lavfi", "-i", "color=s=256x256:d=0.1", "-c:v", codec, "-f", "null", "-"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if works { args(&["-c:v", codec, "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", ["25", "19", "14"][q], "-b:v", "0", "-profile:v", if large { "main" } else { "high" }, if large { "-spatial_aq" } else { "-spatial-aq" }, "1", "-tag:v", if large { "hvc1" } else { "avc1" }]) } else { args(&["-c:v", "libx264", "-preset", "medium", "-crf", ["23", "18", "13"][q]]) }
}

impl Film {
    pub fn new(movie: Movie, out: PathBuf, home: &Path, programs: &mut Programs) -> Result<Film> {
        let f = ffmpeg().context(tr!("FFmpeg is needed to make a video. Put ffmpeg.exe into a folder on the PATH or into C:\\ffmpeg.", "영상을 만들려면 ffmpeg가 필요합니다. ffmpeg.exe를 PATH에 있는 폴더나 C:\\ffmpeg에 넣어 주세요."))?;
        let tables = movie.tables(); let seconds = Movie::length(&tables); ensure!(seconds > 0.05, tr!("There are no scenes.", "장면이 없습니다.")); let all = (seconds * movie.fps as f64).ceil() as u64; let [w, h] = movie.size;
        if let Some(d) = out.parent() { std::fs::create_dir_all(d)?; }
        let (part, wave) = (out.with_extension("part.mp4"), out.with_extension("part.wav"));
        let mut c = quiet(&f); c.args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "nv12", "-color_range", "tv", "-colorspace", "bt709", "-s"]).arg(format!("{w}x{h}")).args(["-r", &movie.fps.to_string(), "-i", "-"]).args(encoder(&f, movie.quality, movie.size)).args(["-pix_fmt", "yuv420p"]).args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]).arg(&part);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("ffmpeg")?; let mut pipe = child.stdin.take().unwrap();
        let (pictures, take) = sync_channel::<Vec<u8>>(4); let (back, spare) = sync_channel::<Vec<u8>>(8); let ended = Arc::new(Mutex::new(None)); let stop = Arc::new(AtomicBool::new(false));
        let (tell, no, a, b, to) = (ended.clone(), stop.clone(), part.clone(), wave.clone(), out.clone());
        std::thread::spawn(move || {
            let mut bad = None; for p in take { if no.load(Ordering::Relaxed) { break; } if let Err(e) = pipe.write_all(&p) { bad = Some(e.to_string()); break; } let _ = back.try_send(p); }
            drop(pipe); let done = child.wait_with_output(); let clean = || { let _ = std::fs::remove_file(&a); let _ = std::fs::remove_file(&b); };
            let r = (|| -> Result<(), String> {
                if no.load(Ordering::Relaxed) { return Err(tr!("Stopped.", "그만두었습니다.").into()); }
                let d = done.map_err(|e| e.to_string())?; if !d.status.success() || bad.is_some() { return Err(trf!("The video could not be made: {}", "영상을 만들지 못했습니다: {}", String::from_utf8_lossy(&d.stderr).lines().last().map(String::from).or(bad).unwrap_or_default())); }
                // Picture and sound come together at the end.
                let d = quiet(&f).args(["-y", "-v", "error", "-i"]).arg(&a).arg("-i").arg(&b).args(["-c:v", "copy", "-c:a", "aac", "-b:a", "256k", "-shortest", "-movflags", "+faststart"]).arg(&to).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
                if d.status.success() { Ok(()) } else { Err(trf!("The sound could not be added: {}", "소리를 넣지 못했습니다: {}", String::from_utf8_lossy(&d.stderr).lines().last().unwrap_or(""))) }
            })();
            clean(); *tell.lock().unwrap() = Some(r);
        });
        let mut track = std::io::BufWriter::new(std::fs::File::create(&wave)?); track.write_all(&[0; 44])?;
        let mut sound = Sound::new(home); let mixer = sound.by_hand().context("sound")?; sound.set_volume(movie.game_gain); if movie.weather.on || movie.clips.iter().any(|c| c.weather.is_some_and(|w| w.on)) { sound.weather(home); }
        let mut part_ = |colour: bool| -> Result<_> { let mut d = Defines::new(); if colour { d.insert("COLOUR".into(), 1); }
            let p = programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom;\nvoid main() {\n  vec3 c = texture(tFrom, vec2(vUv.x, 1.0 - vUv.y)).rgb; float y = dot(c, vec3(0.2126, 0.7152, 0.0722));\n  #ifdef COLOUR\n    outColor = vec4(vec2(c.b - y, c.r - y) / vec2(1.8556, 1.5748) * 224.0 / 255.0 + 128.0 / 255.0, 0.0, 1.0);\n  #else\n    outColor = vec4((y * 219.0 + 16.0) / 255.0);\n  #endif\n}", &d)?;
            Ok((p.clone(), p.block(), if colour { Target::new(w as i32 / 2, h as i32 / 2, gl::RG8, false, false) } else { Target::new(w as i32, h as i32, gl::R8, false, false) })) };
        let yuv = [part_(false)?, part_(true)?];
        let bytes = (w * h * 3 / 2) as isize; let mut pbo = [0; 3]; unsafe { gl::CreateBuffers(3, pbo.as_mut_ptr()); for b in pbo { gl::NamedBufferStorage(b, bytes, std::ptr::null(), gl::MAP_READ_BIT); } }
        let picture = |f| Target::new(w as i32, h as i32, f, true, false);
        Ok(Film { yuv, screen: Screen::new(), tables, n: 0, all, out, part, wave, pictures: Some(pictures), spare, ended, stop, started: Instant::now(), one: picture(gl::RGBA8), mid: picture(gl::RGBA8), sum: picture(gl::RGBA16F), held: picture(gl::RGBA8), pbo, waiting: Default::default(), sound, mixer, samples: vec![], track: Some(track), heard: 0, of: String::new(), closing: false, blur: None, moments: 0, movie })
    }

    pub fn progress(&self) -> (f32, String) {
        if self.closing { return (1.0, tr!("Adding the sound and finishing", "소리를 넣고 마무리하는 중").into()); }
        let s = self.started.elapsed().as_secs_f64(); let left = if self.n > 10 { s / self.n as f64 * (self.all - self.n) as f64 } else { f64::INFINITY };
        (self.n as f32 / self.all.max(1) as f32, trf!("{} / {} frames{}", "{} / {}장{}", self.n, self.all, if left.is_finite() { format!("  ·  {}", if left < 60.0 { trf!("about {:.0} seconds left", "약 {:.0}초 남았습니다", left.max(1.0)) } else { trf!("about {:.0} minutes left", "약 {:.0}분 남았습니다", (left / 60.0).ceil()) }) } else { String::new() }))
    }
    pub fn cancel(&mut self) { self.stop.store(true, Ordering::Relaxed); self.pictures = None; self.closing = true; }
    /// Seconds since it was begun.
    pub fn took(&self) -> f64 { self.started.elapsed().as_secs_f64() }
    /// Whether every picture has been drawn.
    pub fn drawn(&self) -> bool { self.n >= self.all }
    /// How it ended, once it has.
    pub fn over(&self) -> Option<Result<(), String>> { self.ended.lock().unwrap().clone() }

    /// Gets the sounds of a demo. Returns whether all of them are there.
    pub fn listen(&mut self, d: &Demo) -> bool { if self.of != d.meta.id { self.of = d.meta.id.clone(); self.sound.preload(d); } self.sound.ready() }

    /// Takes the finished picture from the graphics card and passes on one that was taken before.
    pub fn pass(&mut self, stream: &mut Stream) -> Result<()> {
        let [w, h] = self.movie.size;
        if self.waiting.len() == 3 { self.send()?; }
        let b = self.pbo[(self.n % 3) as usize];
        for (k, (p, block, to)) in self.yuv.iter().enumerate() {
            to.bind(); let at = stream.put(&block.bytes, 256);
            unsafe {
                gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, block.bytes.len() as isize); gl::BindTextureUnit(0, self.one.color); self.screen.draw(); gl::DepthMask(1);
                gl::BindFramebuffer(gl::READ_FRAMEBUFFER, to.id); gl::ReadBuffer(gl::COLOR_ATTACHMENT0); gl::PixelStorei(gl::PACK_ALIGNMENT, 1); gl::BindBuffer(gl::PIXEL_PACK_BUFFER, b);
                gl::ReadPixels(0, 0, to.w, to.h, if k == 0 { gl::RED } else { gl::RG }, gl::UNSIGNED_BYTE, if k == 0 { 0 } else { (w * h) as usize } as *mut _); gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0); gl::BindFramebuffer(gl::READ_FRAMEBUFFER, 0);
            }
        }
        self.waiting.push_back(b); self.n += 1; Ok(())
    }
    fn send(&mut self) -> Result<()> {
        let Some(b) = self.waiting.pop_front() else { return Ok(()) }; let n = (self.movie.size[0] * self.movie.size[1] * 3 / 2) as usize; let mut v = self.spare.try_recv().unwrap_or_default(); v.clear(); v.reserve(n);
        unsafe { let at = gl::MapNamedBufferRange(b, 0, n as isize, gl::MAP_READ_BIT) as *const u8; ensure!(!at.is_null(), tr!("The graphics memory could not be read", "그래픽 메모리를 읽지 못했습니다")); v.extend_from_slice(std::slice::from_raw_parts(at, n)); gl::UnmapNamedBuffer(b); }
        if let Some(p) = &self.pictures { p.send(v).ok().with_context(|| self.over().and_then(|r| r.err()).unwrap_or_else(|| tr!("FFmpeg has stopped.", "ffmpeg가 멈췄습니다.").into()))?; }
        Ok(())
    }
    /// The sound of one picture.
    pub fn hear(&mut self) -> Result<()> {
        let upto = (self.n + 1) * 48000 / self.movie.fps as u64; let mut left = (upto - self.heard) as usize; self.heard = upto;
        while left > 0 { let some = left.min(960); self.samples.clear(); self.samples.resize(some, [0.0; 2]); self.mixer.render(&mut self.samples); let b: Vec<u8> = self.samples.iter().flatten().flat_map(|s| ((s * 0.86 * 32767.0) as i16).to_le_bytes()) /* room for what happens between two samples */.collect(); if let Some(t) = &mut self.track { t.write_all(&b)?; } left -= some; }
        Ok(())
    }
    /// All pictures are drawn: hands over what is left and closes the files.
    pub fn close(&mut self) -> Result<()> {
        if self.closing { return Ok(()); } while !self.waiting.is_empty() { self.send()?; }
        if let Some(t) = self.track.take() {
            use std::io::{Seek, SeekFrom}; let mut f = t.into_inner().map_err(|e| anyhow::anyhow!("{e}"))?; let n = (self.heard * 4) as u32; let mut w = b"RIFF".to_vec();
            w.extend((36 + n).to_le_bytes()); w.extend(b"WAVEfmt "); w.extend(16u32.to_le_bytes()); w.extend(1u16.to_le_bytes()); w.extend(2u16.to_le_bytes()); w.extend(48000u32.to_le_bytes()); w.extend(192000u32.to_le_bytes()); w.extend(4u16.to_le_bytes()); w.extend(16u16.to_le_bytes()); w.extend(b"data"); w.extend(n.to_le_bytes());
            f.seek(SeekFrom::Start(0))?; f.write_all(&w)?; f.flush()?;
        }
        self.pictures = None; self.closing = true; Ok(())
    }
}
impl Drop for Film { fn drop(&mut self) { if self.over().is_none() { self.stop.store(true, Ordering::Relaxed); } self.pictures = None; unsafe { gl::DeleteBuffers(3, self.pbo.as_ptr()); } let _ = (&self.part, &self.wave); } }
