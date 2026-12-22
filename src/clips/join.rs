//! Reading finished videos: how long one is, a picture out of it, and joining or cutting
//! videos into a new one without making the pictures again (so it is quick and loses nothing).

use super::video::SECOND;
use std::path::{Path, PathBuf};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING, Result};

const ANY: u32 = MF_SOURCE_READER_ANY_STREAM.0 as u32;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
const ENDED: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;

fn reader(path: &Path, pictures: bool) -> Result<IMFSourceReader> {
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        if pictures {
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        }
        MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)
    }
}

/// What a video is: how long, how big its pictures are, how many a second, and how many
/// sound tracks it has.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Info {
    /// In 100-nanosecond steps.
    pub length: i64,
    pub w: u32,
    pub h: u32,
    pub fps: f32,
    pub sounds: u32,
}

pub fn info(path: &Path) -> Result<Info> {
    unsafe {
        let r = reader(path, false)?;
        let length = u64::try_from(&r.GetPresentationAttribute(SOURCE, &MF_PD_DURATION)?).unwrap_or(0) as i64;
        let kind = r.GetNativeMediaType(VIDEO, 0)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let rate = kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
        let fps = if rate as u32 > 0 { (rate >> 32) as f32 / rate as u32 as f32 } else { 60.0 };
        let mut sounds = 0;
        let mut i = 0;
        while let Ok(kind) = r.GetNativeMediaType(i, 0) {
            sounds += u32::from(kind.GetGUID(&MF_MT_MAJOR_TYPE).is_ok_and(|g| g == MFMediaType_Audio));
            i += 1;
        }
        Ok(Info { length, w: (size >> 32) as u32, h: size as u32, fps, sounds })
    }
}

/// The picture a video shows at (or just before) `at`: its width, height, and red, green,
/// blue, alpha for each dot.
pub fn picture(path: &Path, at: i64) -> Result<(usize, usize, Vec<u8>)> {
    unsafe {
        let r = reader(path, true)?;
        r.SetStreamSelection(ALL, false)?;
        r.SetStreamSelection(VIDEO, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(VIDEO, None, &want)?;
        if at > 0 {
            r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at))?;
        }
        let (mut flags, mut sample) = (0u32, None);
        // The first read after a seek can come back empty while the decoder starts.
        for _ in 0..30 {
            r.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if sample.is_some() || flags & ENDED != 0 {
                break;
            }
        }
        let sample = sample.ok_or_else(windows::core::Error::empty)?;
        let kind = r.GetCurrentMediaType(VIDEO)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, size as u32 as usize);
        let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut data, None, Some(&mut len))?;
        let bytes = std::slice::from_raw_parts(data, len as usize);
        let row = stride.unsigned_abs() as usize;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            // A stride below nothing means the rows run from the bottom up.
            let from = if stride < 0 { (h - 1 - y) * row } else { y * row };
            let Some(line) = bytes.get(from..from + w * 4) else { break };
            for p in line.chunks_exact(4) {
                rgba.extend([p[2], p[1], p[0], 255]);
            }
        }
        buffer.Unlock()?;
        rgba.resize(w * h * 4, 0);
        Ok((w, h, rgba))
    }
}

/// A stretch of a video to take: the file, and from when to when in it.
#[derive(Clone, PartialEq, Debug)]
pub struct Part {
    pub path: PathBuf,
    pub from: i64,
    pub to: i64,
}

impl Part {
    pub fn whole(path: PathBuf) -> Self {
        Self { path, from: 0, to: i64::MAX }
    }
}

/// Writes the parts one after another into `out`, copying the video and sound as they are.
/// A part can only begin at a picture the video can start from, so it begins at the last one
/// at or before `from` (there is one every second). Gives the new video's length.
pub fn join(parts: &[Part], out: &Path) -> Result<i64> {
    unsafe {
        let mut writer: Option<(IMFSinkWriter, Vec<Option<u32>>)> = None;
        // Which streams hold pictures: a part is timed from its first picture.
        let mut pictures: Vec<bool> = Vec::new();
        let mut offset = 0i64;
        for part in parts {
            let r = reader(&part.path, false)?;
            // Windows reads only the first sound track unless asked for them all.
            r.SetStreamSelection(ALL, true)?;
            if writer.is_none() {
                let w = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_os_str()), None, None)?;
                let mut map = Vec::new();
                let mut i = 0;
                while let Ok(kind) = r.GetNativeMediaType(i, 0) {
                    pictures.push(kind.GetGUID(&MF_MT_MAJOR_TYPE).is_ok_and(|g| g == MFMediaType_Video));
                    let stream = w.AddStream(&kind)?;
                    w.SetInputMediaType(stream, &kind, None)?;
                    map.push(Some(stream));
                    i += 1;
                }
                w.BeginWriting()?;
                writer = Some((w, map));
            }
            let Some((w, map)) = &writer else { continue };
            if part.from > 0 {
                r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(part.from))?;
                // The pictures begin a little before the moment asked for, at one a video can
                // start from. The sound is taken from that same moment, so the part doesn't
                // open with a silent stretch.
                if pictures.iter().any(|p| *p) {
                    let (mut flags, mut first, mut sample) = (0u32, 0i64, None);
                    r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut first), Some(&mut sample))?;
                    r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(if sample.is_some() { first.max(0) } else { part.from }))?;
                }
            }
            // Times in the part are counted from its first picture.
            let mut base: Option<i64> = None;
            let mut end = 0i64;
            let mut open = map.len();
            let mut done = vec![false; map.len()];
            let mut early: Vec<(u32, i64, IMFSample)> = Vec::new();
            while open > 0 {
                let (mut stream, mut flags, mut at, mut sample) = (0u32, 0u32, 0i64, None);
                r.ReadSample(ANY, 0, Some(&mut stream), Some(&mut flags), Some(&mut at), Some(&mut sample))?;
                let s = stream as usize;
                // A part with a sound track the first part didn't have: that track is left out.
                if s >= map.len() {
                    if flags & ENDED != 0 {
                        break;
                    }
                    r.SetStreamSelection(stream, false)?;
                    continue;
                }
                if (flags & ENDED != 0 || at >= part.to) && !done[s] {
                    done[s] = true;
                    open -= 1;
                    // Past the end asked for: nothing more is wanted from this stream.
                    if flags & ENDED == 0 {
                        r.SetStreamSelection(stream, false)?;
                    }
                    continue;
                }
                // The end again, of a stream already finished: there is nothing left to read.
                if flags & ENDED != 0 {
                    break;
                }
                let (Some(sample), Some(to)) = (sample, map[s]) else { continue };
                if done[s] {
                    continue;
                }
                // Sound read before the first picture waits for it, to be timed from the same moment.
                if base.is_none() && !pictures.get(s).copied().unwrap_or(false) && pictures.iter().any(|p| *p) {
                    early.push((to, at, sample));
                    continue;
                }
                let base = *base.get_or_insert(at);
                for (to, at, sample) in early.drain(..).chain([(to, at, sample)]) {
                    // Sound from before the first picture is left out.
                    if at < base {
                        continue;
                    }
                    let new = at - base + offset;
                    sample.SetSampleTime(new)?;
                    // A picture also carries the time it is to be opened up at, counted in the
                    // part it came from. Left as it is, that time runs backwards where one part
                    // follows another, and the file's writer then throws those pictures away.
                    // Padloom's recordings have their pictures in order, so it isn't needed.
                    let _ = sample.DeleteItem(&MFSampleExtension_DecodeTimestamp);
                    end = end.max(new + sample.GetSampleDuration().unwrap_or(0));
                    w.WriteSample(to, &sample)?;
                }
            }
            offset = end.max(offset);
        }
        let Some((w, _)) = writer else { return Err(windows::core::Error::empty()) };
        w.Finalize()?;
        Ok(offset)
    }
}

/// Cuts a stretch out of a video to the exact picture: it begins with the picture that is on
/// screen at `from` and ends just before `to`. A video can only begin at certain pictures, so
/// for any other beginning the pictures are made again (the sound is copied as it is), which
/// takes a few seconds. `told` hears how far along it is, from 0 to 1. Gives the new length.
pub fn cut_exact(path: &Path, from: i64, to: i64, out: &Path, told: &dyn Fn(f32)) -> Result<i64> {
    // The video made here states a length longer than what is in it, which players then show as
    // an empty stretch at the end. Copying it once more writes the length afresh from what it holds.
    let rough = out.with_extension("making.mp4");
    let made = make_exact(path, from, to, &rough, None, told).and_then(|_| join(&[Part::whole(rough.clone())], out));
    let _ = std::fs::remove_file(&rough);
    made
}

/// How a video is made smaller: how many bits a second its pictures get, and how tall they
/// may be.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Smaller {
    pub bits: u32,
    pub max_h: u32,
}

impl Smaller {
    /// What fits a video of this length, with this many sound tracks, into `max_bytes`: the
    /// sound is kept as it is, the pictures get what is left, and the fewer bits there are to
    /// go round the smaller the pictures are made, so they stay clear rather than blocky.
    pub fn to_fit(length: i64, sounds: u32, max_bytes: u64) -> Smaller {
        let secs = (length as f64 / SECOND as f64).max(1.0);
        // Each sound track is 24,000 bytes a second; a little is left for the file's own bookkeeping.
        let for_pictures = max_bytes as f64 * 0.96 - secs * 24_000.0 * sounds as f64;
        let bits = (for_pictures * 8.0 / secs).clamp(150_000.0, 40_000_000.0) as u32;
        let max_h = match bits {
            b if b >= 5_000_000 => 1080,
            b if b >= 1_800_000 => 720,
            b if b >= 700_000 => 480,
            _ => 360,
        };
        Smaller { bits, max_h }
    }
}

/// Makes a copy of a whole video that is no bigger than `max_bytes`, for places that only take
/// small files. The pictures are made again with fewer bits, and smaller where that is needed;
/// the sound is copied. `told` hears how far along it is. Gives the size of the copy in bytes.
pub fn shrink(path: &Path, out: &Path, max_bytes: u64, told: &dyn Fn(f32)) -> Result<u64> {
    let about = info(path)?;
    let rough = out.with_extension("making.mp4");
    let mut how = Smaller::to_fit(about.length, about.sounds, max_bytes);
    let mut size = 0;
    // The encoder aims at a number of bits rather than promising it, so a first go that comes
    // out too big is made once more with that much less.
    for go in 0..2 {
        let made = make_exact(path, 0, i64::MAX / 4, &rough, Some(how), &|at| told((go as f32 + at) / 2.0)).and_then(|_| join(&[Part::whole(rough.clone())], out));
        let _ = std::fs::remove_file(&rough);
        made?;
        size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
        if size <= max_bytes {
            break;
        }
        how.bits = ((how.bits as f64 * max_bytes as f64 / size as f64 * 0.92) as u32).max(100_000);
    }
    told(1.0);
    Ok(size)
}

fn make_exact(path: &Path, from: i64, to: i64, out: &Path, smaller: Option<Smaller>, told: &dyn Fn(f32)) -> Result<i64> {
    unsafe {
        // Making the pictures smaller is the reader's work, which it does only when asked to.
        let r = if smaller.is_some() {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?
        } else {
            reader(path, false)?
        };
        r.SetStreamSelection(ALL, true)?;
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        let w = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_os_str()), None, &attrs)?;
        let length = u64::try_from(&r.GetPresentationAttribute(SOURCE, &MF_PD_DURATION)?).unwrap_or(0) as i64;
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let mut map: Vec<u32> = Vec::new();
        let mut pictures: Vec<bool> = Vec::new();
        let mut i = 0;
        while let Ok(kind) = r.GetNativeMediaType(i, 0) {
            let picture = kind.GetGUID(&MF_MT_MAJOR_TYPE).is_ok_and(|g| g == MFMediaType_Video);
            if picture {
                // The pictures are opened up, to be made again from the one asked for.
                let plain = MFCreateMediaType()?;
                plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                plain.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                let full = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let size = smaller.map_or(full, |s| {
                    let (w, h) = super::video::fit((full >> 32) as u32, full as u32, s.max_h);
                    (w as u64) << 32 | h as u64
                });
                if size != full {
                    plain.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
                }
                r.SetCurrentMediaType(i, None, &plain)?;
                let opened = r.GetCurrentMediaType(i)?;
                let made = MFCreateMediaType()?;
                made.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                made.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                made.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                made.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
                made.SetUINT64(&MF_MT_FRAME_RATE, kind.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((60 << 32) | 1))?;
                made.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
                // As many bits a second as the video has now and a little over, so it loses little.
                let now = if length > 0 { (bytes as f64 * 8.0 * SECOND as f64 / length as f64) as u32 } else { 0 };
                made.SetUINT32(&MF_MT_AVG_BITRATE, smaller.map_or(((now as f64 * 1.15) as u32).clamp(1_500_000, 80_000_000), |s| s.bits))?;
                let stream = w.AddStream(&made)?;
                w.SetInputMediaType(stream, &opened, None)?;
                map.push(stream);
            } else {
                let stream = w.AddStream(&kind)?;
                w.SetInputMediaType(stream, &kind, None)?;
                map.push(stream);
            }
            pictures.push(picture);
            i += 1;
        }
        w.BeginWriting()?;
        r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(from.max(0)))?;
        let to = to.min(length.max(1));
        let mut done = vec![false; map.len()];
        let mut open = map.len();
        let mut end = 0i64;
        while open > 0 {
            let (mut stream, mut flags, mut at, mut sample) = (0u32, 0u32, 0i64, None);
            r.ReadSample(ANY, 0, Some(&mut stream), Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            let s = stream as usize;
            if s >= map.len() {
                break;
            }
            if flags & ENDED != 0 || at >= to {
                if done[s] {
                    break;
                }
                done[s] = true;
                open -= 1;
                if flags & ENDED == 0 {
                    r.SetStreamSelection(stream, false)?;
                }
                continue;
            }
            let Some(sample) = sample else { continue };
            let lasts = sample.GetSampleDuration().unwrap_or(0);
            // Before the stretch: a picture that is over by `from`, or sound from before it.
            if (pictures[s] && at + lasts.max(1) <= from) || (!pictures[s] && at < from) {
                continue;
            }
            let new = (at - from).max(0);
            sample.SetSampleTime(new)?;
            end = end.max(new + lasts);
            w.WriteSample(map[s], &sample)?;
            if pictures[s] {
                told(((at - from) as f32 / (to - from).max(1) as f32).clamp(0.0, 1.0));
            }
        }
        w.Finalize()?;
        Ok(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_copy_gets_the_bits_that_fit_and_smaller_pictures_when_they_are_few() {
        // Thirty seconds with one sound track into 10 MB: about 2.4 million bits a second for the pictures.
        let short = Smaller::to_fit(30 * SECOND, 1, 10_000_000);
        assert!((2_300_000..2_500_000).contains(&short.bits), "{}", short.bits);
        assert_eq!(short.max_h, 720);
        // Ten seconds has plenty; two minutes has little, and a second sound track takes its share.
        assert_eq!(Smaller::to_fit(10 * SECOND, 1, 10_000_000).max_h, 1080);
        let long = Smaller::to_fit(120 * SECOND, 2, 10_000_000);
        assert!(long.bits < 300_000 && long.max_h == 360, "{long:?}");
        // The whole of it stays within the limit: pictures and sound together.
        let total = |s: Smaller, secs: u64, sounds: u64| s.bits as u64 / 8 * secs + 24_000 * secs * sounds;
        assert!(total(short, 30, 1) <= 10_000_000 && total(long, 120, 2) <= 10_000_000);
    }
}

/// Dev aid: what each stream of a video holds: how many samples, from when to when, and how
/// long they last added up.
pub fn dump(path: &Path) -> Result<String> {
    unsafe {
        let r = reader(path, false)?;
        r.SetStreamSelection(ALL, true)?;
        let mut count = 0;
        while r.GetNativeMediaType(count, 0).is_ok() {
            count += 1;
        }
        let mut seen: Vec<(u32, i64, i64, i64)> = vec![(0, i64::MAX, i64::MIN, 0); count as usize];
        let mut left = count;
        while left > 0 {
            let (mut stream, mut flags, mut at, mut sample) = (0u32, 0u32, 0i64, None);
            r.ReadSample(ANY, 0, Some(&mut stream), Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            let s = stream as usize;
            if s >= seen.len() {
                break;
            }
            match sample {
                Some(sample) => {
                    let lasts = sample.GetSampleDuration().unwrap_or(0);
                    seen[s] = (seen[s].0 + 1, seen[s].1.min(at), seen[s].2.max(at + lasts), seen[s].3 + lasts);
                }
                None if flags & ENDED != 0 => {
                    left -= 1;
                    if left > 0 {
                        r.SetStreamSelection(stream, false)?;
                    }
                }
                None => {}
            }
            if seen.iter().map(|x| x.0).sum::<u32>() > 200_000 {
                break;
            }
        }
        Ok(seen.iter().enumerate().map(|(i, (n, from, to, sum))| format!("stream {i}: {n} samples, {from}..{to}, lasting {sum} in all")).collect::<Vec<_>>().join("\n"))
    }
}

/// How a length reads: "0:42", "12:05".
pub fn clock(length: i64) -> String {
    let secs = (length + SECOND / 2) / SECOND;
    format!("{}:{:02}", secs / 60, secs % 60)
}
