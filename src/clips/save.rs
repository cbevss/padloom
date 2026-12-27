//! Saving an edit as a new video. Every picture is drawn as the editor shows it and every
//! sound mixed as it plays there. Where all there is to do is take the end off, the clip is
//! copied as it is instead, which is instant and loses nothing.

use super::edit::{Edit, Spot};
use super::join;
use super::look::{Order, Painter, Scene, to_nv12};
use super::read::Reel;
use super::sound::{self, Mix};
use super::tag::{self, Voice};
use super::video::SECOND;
use crate::model::ClipQuality;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HSTRING, Result};

/// What kind of file is wanted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct How {
    /// The most dots its shorter side may have; 0 keeps the clip's own.
    pub side: u32,
    /// The biggest the file may be.
    pub max_bytes: Option<u64>,
}

/// A video being written from pictures and sound made here.
pub struct Film {
    writer: IMFSinkWriter,
    video: u32,
    sounds: Vec<u32>,
}

// Windows' video objects may be used from any thread; they are only ever used from one at a time.
unsafe impl Send for Film {}

fn pack(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// Adds a sound track to a video being written: samples go in, compressed sound comes out.
pub fn add_sound(writer: &IMFSinkWriter) -> Result<u32> {
    use super::audio::RATE;
    unsafe {
        let kind = |form| -> Result<IMFMediaType> {
            let k = MFCreateMediaType()?;
            k.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            k.SetGUID(&MF_MT_SUBTYPE, form)?;
            k.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            k.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            k.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            Ok(k)
        };
        let out = kind(&MFAudioFormat_AAC)?;
        out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
        let stream = writer.AddStream(&out)?;
        let input = kind(&MFAudioFormat_PCM)?;
        input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4)?;
        input.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        writer.SetInputMediaType(stream, &input, None)?;
        Ok(stream)
    }
}

fn write(writer: &IMFSinkWriter, stream: u32, bytes: &[u8], at: i64, lasts: i64) -> Result<()> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut to = std::ptr::null_mut();
        buffer.Lock(&mut to, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(at)?;
        sample.SetSampleDuration(lasts)?;
        writer.WriteSample(stream, &sample)
    }
}

/// Writes samples to a track made by [`add_sound`].
pub fn write_sound(writer: &IMFSinkWriter, stream: u32, pcm: &[[i16; 2]], at: i64) -> Result<()> {
    if pcm.is_empty() {
        return Ok(());
    }
    // Two 16-bit numbers side by side are four bytes, whatever they say.
    let bytes = unsafe { std::slice::from_raw_parts(pcm.as_ptr().cast::<u8>(), pcm.len() * 4) };
    write(writer, stream, bytes, at, pcm.len() as i64 * SECOND / super::audio::RATE as i64)
}

impl Film {
    /// `rate` is pictures a second as a fraction: 60 and 1, or 60,000 and 1,001.
    pub fn create(path: &Path, size: (u32, u32), rate: (u32, u32), bits: u32, sounds: usize) -> Result<Self> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;
            let kind = |form| -> Result<IMFMediaType> {
                let k = MFCreateMediaType()?;
                k.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                k.SetGUID(&MF_MT_SUBTYPE, form)?;
                k.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                k.SetUINT64(&MF_MT_FRAME_SIZE, pack(size.0, size.1))?;
                k.SetUINT64(&MF_MT_FRAME_RATE, pack(rate.0, rate.1))?;
                k.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                // The rule the colours are written by, so players read them back by the same one.
                k.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                k.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                k.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                k.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(k)
            };
            let out = kind(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = writer.AddStream(&out)?;
            let input = kind(&MFVideoFormat_NV12)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, size.0)?;
            let mut tune = None;
            MFCreateAttributes(&mut tune, 2)?;
            let tune = tune.ok_or_else(windows::core::Error::empty)?;
            // A picture it can start from once a second, and the pictures in order, so the
            // result can itself be cut and joined.
            tune.SetUINT32(&CODECAPI_AVEncMPVGOPSize, rate.0.div_ceil(rate.1.max(1)))?;
            tune.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
            writer.SetInputMediaType(video, &input, &tune)?;
            let tracks = (0..sounds).map(|_| add_sound(&writer)).collect::<Result<_>>()?;
            writer.BeginWriting()?;
            Ok(Self { writer, video, sounds: tracks })
        }
    }

    /// Writes a picture made by [`to_nv12`].
    pub fn picture(&self, dots: &[u8], at: i64, lasts: i64) -> Result<()> {
        write(&self.writer, self.video, dots, at, lasts)
    }

    pub fn sound(&self, track: usize, pcm: &[[i16; 2]], at: i64) -> Result<()> {
        self.sounds.get(track).map_or(Ok(()), |s| write_sound(&self.writer, *s, pcm, at))
    }

    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

/// The finished picture's size when its shorter side has at most `side` dots.
pub fn sized((w, h): (u32, u32), side: u32) -> (u32, u32) {
    let short = w.min(h);
    let k = if side > 0 && short > side { side as f64 / short as f64 } else { 1.0 };
    let even = |v: u32| (((v as f64 * k) / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// How big a saved edit will be, roughly, in bytes.
pub fn guess(edit: &Edit, how: &How) -> u64 {
    if let Some(cut) = copied(edit, how) {
        let c = &edit.clips[0];
        let whole = std::fs::metadata(&c.path).map_or(0, |m| m.len());
        return (whole as f64 * (cut as f64 / c.length.max(1) as f64)) as u64;
    }
    let secs = edit.length() as f64 / SECOND as f64;
    let size = sized(edit.canvas(), how.side);
    let bytes = (bits(edit, size, 60) as f64 / 8.0 + 24_000.0) * secs;
    how.max_bytes.map_or(bytes as u64, |m| m.min(bytes as u64))
}

/// How many bits a second the pictures get: about what the clips had for their size, so
/// little is lost and the file doesn't grow for nothing.
fn bits(edit: &Edit, size: (u32, u32), fps: u32) -> u32 {
    let had = edit.clips.iter().map(|c| {
        let bytes = std::fs::metadata(&c.path).map_or(0, |m| m.len()) as f64;
        let share = (size.0 as f64 * size.1 as f64) / (c.size.0.max(1) as f64 * c.size.1.max(1) as f64);
        bytes * 8.0 * SECOND as f64 / c.length.max(1) as f64 * share.min(1.0).powf(0.8)
    }).fold(0.0, f64::max);
    ((had * 1.25) as u32).clamp(super::bit_rate(ClipQuality::Low, size, fps), super::bit_rate(ClipQuality::High, size, fps))
}

/// How much of the clip is kept, when it can simply be copied: only its end is taken off,
/// nothing else is changed, and its first sound track has all of its sound in it (players play
/// only that one, so a voice beside it is mixed in).
fn copied(edit: &Edit, how: &How) -> Option<i64> {
    let run = edit.only_cut().filter(|r| r.from == 0)?;
    let as_is = sized(edit.canvas(), how.side) == edit.canvas() && edit.canvas() == edit.clips[0].size;
    let fits = how.max_bytes.is_none_or(|m| std::fs::metadata(&edit.clips[0].path).is_ok_and(|f| f.len() <= m));
    (as_is && fits && join::info(&edit.clips[0].path).is_ok_and(|i| first_is_all(&sound::voices(&edit.clips[0].path, i.sounds as usize)))).then_some(run.to)
}

fn first_is_all(voices: &[Voice]) -> bool {
    voices.len() <= 1 || (voices[0] == Voice::All && !voices.contains(&Voice::Mic))
}

/// Saves an edit. `told` hears how far along it is, 0 to 1; setting `stop` ends it early.
/// Gives the file's size, or None when it was stopped.
pub fn save(edit: &Edit, out: &Path, how: &How, told: &(dyn Fn(f32) + Sync), stop: &AtomicBool) -> Result<Option<u64>> {
    let made = make(edit, out, how, told, stop);
    if !matches!(made, Ok(Some(_))) {
        let _ = std::fs::remove_file(out);
    }
    made
}

fn make(edit: &Edit, out: &Path, how: &How, told: &(dyn Fn(f32) + Sync), stop: &AtomicBool) -> Result<Option<u64>> {
    let size_of = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    if let Some(to) = copied(edit, how) {
        let to = if to >= edit.clips[0].length { i64::MAX / 4 } else { to };
        join::join(&[join::Part { path: edit.clips[0].path.clone(), from: 0, to }], out)?;
        // Its sound tracks came along, so what they are does too.
        if let Some(t) = tag::read(&edit.clips[0].path) {
            let _ = tag::write(out, &tag::Tag { id: String::new(), ..t });
        }
        told(1.0);
        return Ok(Some(size_of(out)));
    }
    let rate = join::beat(&edit.clips[0].path)?;
    let fps = rate.0.div_ceil(rate.1);
    let mut size = sized(edit.canvas(), how.side);
    let mut bits = bits(edit, size, fps);
    if let Some(most) = how.max_bytes {
        let fit = join::Smaller::to_fit(edit.length(), 1, most);
        if fit.bits < bits {
            bits = fit.bits;
            size = sized(size, fit.max_h);
        }
    }
    // The encoder aims at a number of bits rather than promising it: one that comes out too
    // big is made again with that much less.
    let goes = if how.max_bytes.is_some() { 3 } else { 1 };
    for go in 0..goes {
        if !render(edit, out, size, rate, bits, &|at| told(at * 0.999), stop)? {
            return Ok(None);
        }
        let bytes = size_of(out);
        match how.max_bytes {
            Some(most) if bytes > most && go + 1 < goes => bits = ((bits as f64 * most as f64 / bytes as f64 * 0.92) as u32).max(80_000),
            _ => break,
        }
    }
    told(1.0);
    Ok(Some(size_of(out)))
}

/// A picture ready to be written, and how far along the video it is.
struct Ready {
    dots: Arc<Vec<u8>>,
    n: i64,
}

/// Draws and writes the whole edit. False when it was stopped.
fn render(edit: &Edit, out: &Path, size: (u32, u32), rate: (u32, u32), bits: u32, told: &(dyn Fn(f32) + Sync), stop: &AtomicBool) -> Result<bool> {
    // Sound is opened up in the background when an edit is opened; what is left is waited for.
    let mut mix = Mix::new(edit);
    if !mix.done() {
        while !mix.done() {
            if stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        mix = Mix::new(edit);
    }
    let film = Film::create(out, size, rate, bits, usize::from(!mix.silent()))?;
    let when = |n: i64| (n as i128 * SECOND as i128 * rate.1 as i128 / rate.0 as i128) as i64;
    let length = edit.length();
    let count = ((length as f64 / when(1).max(1) as f64).round() as i64).max(1);
    let quit = AtomicBool::new(false);
    let halt = || stop.load(Ordering::Relaxed) || quit.load(Ordering::Relaxed);
    let whole = std::thread::scope(|s| -> Result<bool> {
        let (send, take) = std::sync::mpsc::sync_channel::<Ready>(4);
        let halt = &halt;
        let drawing = s.spawn(move || draw_all(edit, size, count, &when, halt, &|r| send.send(r).is_ok()));
        let mut heard = 0i64;
        let samples = mix.length().min(when(count) * super::audio::RATE as i64 / SECOND);
        let mut pcm = vec![[0i16; 2]; 4800];
        let written = (|| -> Result<bool> {
            let mut got = 0;
            for r in &take {
                // Sound goes in alongside the pictures, a tenth of a second at a time.
                while !mix.silent() && heard < samples && heard * SECOND / super::audio::RATE as i64 <= when(r.n) {
                    let n = (samples - heard).min(4800) as usize;
                    mix.run(heard, &mut pcm[..n]);
                    film.sound(0, &pcm[..n], heard * SECOND / super::audio::RATE as i64)?;
                    heard += n as i64;
                }
                film.picture(&r.dots, when(r.n), when(r.n + 1) - when(r.n))?;
                got += 1;
                told(got as f32 / count as f32);
            }
            Ok(got == count)
        })();
        quit.store(true, Ordering::Relaxed);
        drop(take);
        drawing.join().unwrap_or_else(|_| Err(windows::core::Error::empty()))?;
        written
    })?;
    if stop.load(Ordering::Relaxed) || !whole {
        // Let go of unfinished, so the file can be taken away.
        drop(film);
        return if stop.load(Ordering::Relaxed) { Ok(false) } else { Err(windows::core::Error::empty()) };
    }
    film.finish()?;
    Ok(true)
}

/// Draws every picture of the video in turn and hands each over; ends early when one isn't taken.
fn draw_all(edit: &Edit, size: (u32, u32), count: i64, when: &(dyn Fn(i64) -> i64 + Sync), halt: &(dyn Fn() -> bool + Sync), give: &dyn Fn(Ready) -> bool) -> Result<()> {
    let runs = edit.runs();
    let mut painter = Painter::default();
    let mut reel: Option<(PathBuf, Reel)> = None;
    let mut bgra = Vec::new();
    // The picture made last, and what it was made of.
    let mut last: Option<(usize, i64, Scene, Arc<Vec<u8>>)> = None;
    for n in 0..count {
        if halt() {
            return Ok(());
        }
        let half = (when(n + 1) - when(n)) / 2;
        let Some(r) = runs.iter().find(|r| when(n) + half < r.ends()).or(runs.last()) else { return Ok(()) };
        // The middle of the picture's time, so rounding never lands on the one before.
        let at = r.at(when(n).max(r.starts) + (half as f64 / (r.speed as f64).max(1.0)) as i64);
        let path = &edit.clips[r.clip].path;
        if reel.as_ref().is_none_or(|x| x.0 != *path) {
            reel = Some((path.clone(), Reel::open(path)?));
        }
        let Some((_, reel)) = &mut reel else { return Ok(()) };
        if !reel.go(at, halt)? {
            return Err(windows::core::Error::empty());
        }
        let held = reel.at().map_or(at, |h| h.0);
        let scene = Scene { light: edit.light(when(n)), ..super::play::scene(edit, Spot { clip: r.clip, at }) };
        let same = last.as_ref().is_some_and(|l| l.0 == r.clip && l.1 == held && l.2 == scene);
        if !same {
            let (w, h) = (size.0 as usize, size.1 as usize);
            reel.look(|dots| painter.draw(&dots, &scene, w, h, Order::Bgra, &mut bgra))?;
            let mut dots = Vec::new();
            to_nv12(&bgra, w, h, &mut dots);
            last = Some((r.clip, held, scene, Arc::new(dots)));
        }
        let Some((.., dots)) = &last else { return Ok(()) };
        if !give(Ready { dots: dots.clone(), n }) {
            return Ok(());
        }
    }
    Ok(())
}

/// Saves the picture at a moment, as big as the finished video, as a PNG.
pub fn still(edit: &Edit, spot: Spot, out: &Path) -> std::result::Result<(), String> {
    let make = || -> Result<Vec<u8>> {
        let mut reel = Reel::open(&edit.clips[spot.clip].path)?;
        reel.go(spot.at, &|| false)?;
        let (w, h) = edit.canvas();
        let mut rgba = Vec::new();
        reel.look(|dots| Painter::default().draw(&dots, &super::play::scene(edit, spot), w as usize, h as usize, Order::Rgba, &mut rgba))?;
        Ok(rgba)
    };
    let (w, h) = edit.canvas();
    let rgba = make().map_err(|e| e.message())?;
    image::RgbaImage::from_raw(w, h, rgba).ok_or_else(String::new)?.save(out).map_err(|e| e.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::super::edit::{Fill, Music, Shape, View};
    use super::super::sound::Sound;
    use super::*;

    pub const W: usize = 320;
    pub const H: usize = 180;

    pub fn scratch(name: &str) -> PathBuf {
        // Written over each time, so nothing piles up. No two tests use the same name. Not under
        // the project: security software guards videos in Documents from programs it doesn't know.
        let dir = std::env::temp_dir().join("padloom-clip-tests");
        let _ = std::fs::create_dir_all(&dir);
        dir.join(name)
    }

    /// A made-up clip whose pictures say which they are: twelve boxes along the top, black or
    /// white, are the picture's number in twos. Its sound is a tone that goes up each second.
    pub fn reel(path: &Path, pictures: i64, fps: u32, sounds: usize) {
        super::super::video::start_media().unwrap();
        let film = Film::create(path, (W as u32, H as u32), (fps, 1), 3_000_000, sounds).unwrap();
        let mut nv = Vec::new();
        for n in 0..pictures {
            to_nv12(&numbered(n), W, H, &mut nv);
            let at = n * SECOND / fps as i64;
            film.picture(&nv, at, SECOND / fps as i64).unwrap();
            for t in 0..sounds {
                let (a, b) = (n * 48_000 / fps as i64, (n + 1) * 48_000 / fps as i64);
                let pcm: Vec<[i16; 2]> = (a..b).map(|i| [tone(i, t); 2]).collect();
                film.sound(t, &pcm, a * SECOND / 48_000).unwrap();
            }
        }
        film.finish().unwrap();
    }

    /// Makes a clip for pictures of the app: PADLOOM_DEMO=from;to adds the sound tracks a clip
    /// recorded with Discord open has to a video that has none of them.
    #[test]
    #[ignore]
    fn a_demo_clip_is_made() {
        let Ok(names) = std::env::var("PADLOOM_DEMO") else { return };
        let (from, to) = names.split_once(';').unwrap();
        super::super::video::start_media().unwrap();
        let info = join::info(Path::new(from)).unwrap();
        let length = info.length.min(14 * SECOND);
        let frames = (length as f64 / SECOND as f64 * 48_000.0) as i64;
        let talk = |i: i64, every: i64, on: i64, off: i64| if (i / 4800 + off) % every < on { 0.35 + 0.65 * ((i / 700) as f64 * 0.7).sin().abs() } else { 0.0 };
        let tapes: Vec<PathBuf> = (info.sounds as i64..4).map(|t| {
            let path = scratch(&format!("demo {t}.pcm"));
            let pcm: Vec<u8> = (0..frames).flat_map(|i| {
                let game = 0.25 + 0.3 * ((i / 9000) as f64 * 0.37).sin().abs();
                let loud = match t { 0 => game + talk(i, 60, 22, 8) * 0.4, 1 => talk(i, 47, 14, 30), 2 => game, _ => talk(i, 60, 22, 8) * 0.8 };
                let v = ((i as f64 * 0.05).sin() * loud * 9000.0) as i16;
                [v.to_le_bytes(), v.to_le_bytes()].concat()
            }).collect();
            std::fs::write(&path, pcm).unwrap();
            path
        }).collect();
        join::join_with_sound(&[join::Part { path: from.into(), from: 0, to: length }], &[tapes], Path::new(to)).unwrap();
        tag::write(Path::new(to), &tag::Tag { id: tag::new_id(), sounds: if info.sounds == 5 { vec![Voice::All, Voice::Rest, Voice::Discord, Voice::Mic, Voice::Mic] } else { vec![Voice::All, Voice::Mic, Voice::Rest, Voice::Discord] } }).unwrap();
        println!("{:?}", join::info(Path::new(to)));
    }

    fn tone(i: i64, track: usize) -> i16 {
        let hz = if track == 0 { 300.0 + 100.0 * (i / 48_000) as f64 } else { 2000.0 };
        ((i as f64 * hz * std::f64::consts::TAU / 48_000.0).sin() * 8000.0) as i16
    }

    fn numbered(n: i64) -> Vec<u8> {
        let mut p = vec![0u8; W * H * 4];
        for (i, d) in p.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % W, i / W);
            let v = if y < 40 && x < 288 { if n >> (x / 24) & 1 == 1 { 235 } else { 20 } } else if x < W / 2 { 60 } else { 180 };
            d.copy_from_slice(&[v, v, v, 255]);
        }
        p
    }

    /// Reads a picture's number back.
    fn number(rgba: &[u8], w: usize) -> i64 {
        (0..12).map(|b| i64::from(rgba[(20 * w + b * 24 + 12) * 4] > 128) << b).sum()
    }

    /// Every picture of a video, by its number.
    fn numbers(path: &Path) -> Vec<i64> {
        let mut r = Reel::open(path).unwrap();
        let mut p = Painter::default();
        let mut out = Vec::new();
        while r.next().unwrap() {
            out.push(r.look(|d| number(&p.small(&d, W, H), W)).unwrap());
        }
        out
    }

    fn open(path: &Path) -> Edit {
        let i = join::info(path).unwrap();
        Edit::new(path.to_path_buf(), i.length, (i.w, i.h))
    }

    fn saved(edit: &Edit, name: &str, how: How) -> PathBuf {
        let out = scratch(name);
        let bytes = save(edit, &out, &how, &|_| {}, &AtomicBool::new(false)).unwrap();
        assert!(bytes.is_some_and(|b| b > 1000), "{name} came out empty");
        out
    }

    fn at(n: i64) -> Spot {
        Spot { clip: 0, at: n * SECOND / 30 }
    }

    fn pitch(path: &Path, from: f64, to: f64) -> f64 {
        let s = Sound::of(path);
        while !s.done() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let e = open(path);
        let m = Mix::new(&e);
        let mut pcm = vec![[0i16; 2]; ((to - from) * 48_000.0) as usize];
        m.run((from * 48_000.0) as i64, &mut pcm);
        pcm.windows(2).filter(|w| w[0][0] < 0 && w[1][0] >= 0).count() as f64 / (to - from)
    }

    #[test]
    fn sizes_keep_their_shape() {
        assert_eq!(sized((1920, 1080), 0), (1920, 1080));
        assert_eq!(sized((1920, 1080), 720), (1280, 720));
        assert_eq!(sized((1080, 1920), 720), (720, 1280));
        assert_eq!(sized((640, 360), 720), (640, 360));
    }

    #[test]
    fn the_right_pictures_are_kept_in_order() {
        let src = scratch("src.mp4");
        reel(&src, 120, 30, 1);
        assert_eq!(numbers(&src), (0..120).collect::<Vec<_>>());
        // The middle taken out, a slow part and a fast one.
        let mut e = open(&src);
        for n in [20, 50, 70, 90] {
            assert!(e.split(at(n)));
        }
        e.set_keep(0, 1, false);
        e.set_speed(0, 2, 0.5);
        e.set_speed(0, 3, 2.0);
        let out = saved(&e, "parts.mp4", How::default());
        let mut want: Vec<i64> = (0..20).collect();
        want.extend((50..70).flat_map(|n| [n, n]));
        want.extend((70..90).step_by(2));
        want.extend(90..120);
        assert_eq!(numbers(&out), want);
        let i = join::info(&out).unwrap();
        assert!((i.length - e.length()).abs() < SECOND / 25, "{} for {}", i.length, e.length());
        assert_eq!((i.w, i.h, i.sounds), (W as u32, H as u32, 1));
        // The slow part's sound is as high as it was: that second's tone.
        let p = pitch(&out, 0.75, 1.25);
        assert!((p - 400.0).abs() < 12.0, "{p}");
        // A cut that begins partway in.
        let mut e = open(&src);
        e.trim(at(33), true);
        e.trim(at(63), false);
        assert_eq!(numbers(&saved(&e, "cut.mp4", How::default())), (33..63).collect::<Vec<_>>());
        // Taking only the end off copies the clip.
        let mut e = open(&src);
        e.trim(at(60), false);
        assert!(copied(&e, &How::default()).is_some());
        assert_eq!(numbers(&saved(&e, "end.mp4", How::default())), (0..60).collect::<Vec<_>>());
    }

    #[test]
    fn clips_shapes_and_sizes_come_out_as_asked() {
        let (a, b) = (scratch("a.mp4"), scratch("b.mp4"));
        reel(&a, 45, 30, 2);
        reel(&b, 45, 30, 0);
        let mut e = open(&a);
        let i = join::info(&b).unwrap();
        e.add(b.clone(), i.length, (i.w, i.h));
        let out = saved(&e, "both.mp4", How::default());
        assert_eq!(numbers(&out), (0..45).chain(0..45).collect::<Vec<_>>());
        // Two tracks are mixed into one.
        assert_eq!(join::info(&out).unwrap().sounds, 1);
        // Left in black and white, the two halves of a tall frame of its right-hand side.
        let mut e = open(&a);
        assert!(copied(&e, &How::default()).is_none(), "two sound tracks are to be mixed");
        e.view = View { shape: Shape::Tall, fill: Fill::Crop, x: 1.0, y: 0.5, zoom: 1.0 };
        e.music = Some(Music { path: a.clone(), from: 0, loud: 0.3 });
        let out = saved(&e, "tall.mp4", How::default());
        let i = join::info(&out).unwrap();
        assert_eq!((i.w, i.h), (180, 320));
        let (w, h, rgba) = join::picture(&out, SECOND / 2).unwrap();
        let grey = rgba[((h * 3 / 4) * w + w / 2) * 4];
        assert!((172..=188).contains(&grey), "the greys changed: {grey}");
        // Small enough, whatever it takes.
        let out = saved(&open(&a), "small.mp4", How { side: 0, max_bytes: Some(60_000) });
        assert!(std::fs::metadata(&out).unwrap().len() <= 60_000);
        assert_eq!(numbers(&out).len(), 45);
    }

    #[test]
    fn overlay_and_captions_are_in_what_is_saved() {
        use super::super::captions::{Said, Style, lines};
        use super::super::inputs::{self, Overlay};
        let src = scratch("bare.mp4");
        reel(&src, 60, 30, 1);
        inputs::pretend(&src, inputs::made_up(2 * SECOND));
        let mut e = open(&src);
        (e.overlay, e.captions) = (Some(Overlay { on: false, ..Overlay::default() }), Some(Style { on: false, ..Style::default() }));
        e.clips[0].said = Some(super::super::hear::Spoken { lines: lines(vec![Said { text: "stairs".into(), from: 0, to: 2 * SECOND, ..Default::default() }]), done: true });
        assert!(copied(&e, &How::default()).is_some(), "switched off, the clip is copied as it is");
        let dots = |p: &Path| join::picture(p, SECOND / 2).unwrap().2;
        let bare = dots(&saved(&e, "bare out.mp4", How::default()));
        // How much of an area, as left, top, right and bottom, isn't as it was.
        let changed = |now: &[u8], a: [usize; 4]| (a[1]..a[3]).flat_map(|y| (a[0]..a[2]).map(move |x| (y * W + x) * 4)).filter(|i| now[*i].abs_diff(bare[*i]) > 40).count();
        let (low_left, low_middle, top) = ([0, 100, 120, 180], [130, 120, 190, 160], [0, 0, 320, 90]);
        e.overlay = Some(Overlay::default());
        let one = dots(&saved(&e, "overlay.mp4", How::default()));
        assert!(changed(&one, low_left) > 300 && changed(&one, top) == 0, "{} {}", changed(&one, low_left), changed(&one, top));
        assert_eq!(changed(&one, low_middle), 0);
        e.overlay = Some(Overlay { on: false, ..Overlay::default() });
        e.captions = Some(Style::default());
        let out = saved(&e, "captions.mp4", How::default());
        let two = dots(&out);
        assert!(changed(&two, low_middle) > 60 && changed(&two, [0, 100, 90, 180]) == 0 && changed(&two, top) == 0, "{}", changed(&two, low_middle));
        // The pictures under them are the same ones, in the same order.
        assert_eq!(numbers(&out), (0..60).collect::<Vec<_>>());
        inputs::forget(&src);
    }

    #[test]
    fn a_copy_says_what_its_sounds_are() {
        let src = scratch("tagged.mp4");
        reel(&src, 60, 30, 3);
        let sounds = vec![Voice::All, Voice::Rest, Voice::Discord];
        tag::write(&src, &tag::Tag { id: "one".into(), sounds: sounds.clone() }).unwrap();
        let mut e = open(&src);
        e.trim(at(40), false);
        let out = saved(&e, "tagged end.mp4", How::default());
        assert_eq!(join::info(&out).unwrap().sounds, 3);
        // What was pressed belongs to the clip it was cut from, whose times it goes by.
        assert_eq!(tag::read(&out).map(|t| (t.id, t.sounds)), Some((String::new(), sounds)));
        // With one of them muted it can't be a copy.
        e.clips[0].mute.discord = true;
        assert!(copied(&e, &How::default()).is_none());
        assert_eq!(join::info(&saved(&e, "tagged quiet.mp4", How::default())).unwrap().sounds, 1);
    }

    #[test]
    fn stopping_leaves_nothing_behind() {
        let src = scratch("stop.mp4");
        reel(&src, 60, 30, 1);
        let mut e = open(&src);
        e.trim(at(5), true);
        let (stop, out) = (AtomicBool::new(false), scratch("stopped.mp4"));
        let got = save(&e, &out, &How::default(), &|at| stop.store(at > 0.2, Ordering::Relaxed), &stop).unwrap();
        assert!(got.is_none() && !out.exists());
        // A picture of a moment.
        let png = scratch("still.png");
        still(&e, at(41), &png).unwrap();
        let img = image::open(&png).unwrap().to_rgba8();
        assert_eq!((img.width(), number(img.as_raw(), W)), (W as u32, 41));
    }

    #[test]
    fn joined_pieces_play_without_a_gap() {
        // The recorder's own way: pictures in pieces, and the sound as plain samples beside them.
        super::super::video::start_media().unwrap();
        let wave = |i: i64| ((i as f64 * 300.0 * std::f64::consts::TAU / 48_000.0).sin() * 8000.0) as i16;
        let (mut parts, mut sounds) = (Vec::new(), Vec::new());
        for p in 0..3i64 {
            let video = scratch(&format!("piece{p}.mp4"));
            let film = Film::create(&video, (W as u32, H as u32), (30, 1), 2_000_000, 0).unwrap();
            let mut nv = Vec::new();
            for n in 0..30 {
                to_nv12(&numbered(p * 30 + n), W, H, &mut nv);
                film.picture(&nv, n * SECOND / 30, SECOND / 30).unwrap();
            }
            film.finish().unwrap();
            let pcm = scratch(&format!("piece{p}.pcm"));
            std::fs::write(&pcm, (p * 48_000..(p + 1) * 48_000).flat_map(|i| [wave(i).to_le_bytes(); 2].concat()).collect::<Vec<u8>>()).unwrap();
            parts.push(join::Part::whole(video));
            sounds.push(vec![pcm]);
        }
        let out = scratch("joined.mp4");
        let length = join::join_with_sound(&parts, &sounds, &out).unwrap();
        assert!((length - 3 * SECOND).abs() < 10, "{length}");
        assert_eq!(numbers(&out), (0..90).collect::<Vec<_>>());
        let s = Sound::of(&out);
        while !s.done() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut pcm = vec![[0i16; 2]; 3 * 48_000];
        Mix::new(&open(&out)).run(0, &mut pcm);
        // As loud all the way through, with no jump, and in its place to a few thousandths of a second.
        for (n, c) in pcm[2400..3 * 48_000 - 2400].chunks(240).enumerate() {
            let loud = c.iter().map(|f| f[0].saturating_abs()).max().unwrap_or(0);
            assert!((7600..=8400).contains(&loud), "{loud} at {n}");
        }
        let jump = pcm[2400..].windows(2).map(|w| (w[1][0] as i32 - w[0][0] as i32).abs()).max().unwrap_or(0);
        assert!(jump < 420, "{jump}");
        let off = |by: i64| (4800..9600).map(|i| (pcm[i as usize][0] as i64 - wave(i + by) as i64).abs()).sum::<i64>();
        let late = (-80..80).min_by_key(|by| off(*by)).unwrap();
        println!("the sound is {late} samples off (within one swing of the tone)");
    }
}
