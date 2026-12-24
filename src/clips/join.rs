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

/// How many pictures a second a video was made at, as a fraction. What its file states is only
/// an average, which a few missed pictures bring down; this goes by the time between them.
pub fn beat(path: &Path) -> Result<(u32, u32)> {
    unsafe {
        let r = reader(path, false)?;
        r.SetStreamSelection(ALL, false)?;
        r.SetStreamSelection(VIDEO, true)?;
        let mut times = Vec::new();
        while times.len() < 240 {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            if flags & ENDED != 0 {
                break;
            }
            if sample.is_some() {
                times.push(at);
            }
        }
        Ok(beat_of(times))
    }
}

fn beat_of(mut times: Vec<i64>) -> (u32, u32) {
    times.sort_unstable();
    let mut gaps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > SECOND / 500).collect();
    gaps.sort_unstable();
    // The shorter gaps are the ones with nothing missing.
    let Some(gap) = gaps.get(gaps.len() / 4) else { return (60, 1) };
    let fps = SECOND as f64 / *gap as f64;
    const KNOWN: [(u32, u32); 11] = [(15, 1), (24_000, 1001), (24, 1), (25, 1), (30_000, 1001), (30, 1), (50, 1), (60_000, 1001), (60, 1), (120, 1), (144, 1)];
    let of = |k: &(u32, u32)| k.0 as f64 / k.1 as f64;
    let off = |k: &&(u32, u32)| (of(k) - fps).abs();
    match KNOWN.iter().min_by(|a, b| off(a).total_cmp(&off(b))) {
        Some(k) if off(&k) < fps * 0.02 => *k,
        _ => ((fps.round() as u32).clamp(10, 240), 1),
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
    #[cfg(test)]
    pub fn whole(path: PathBuf) -> Self {
        Self { path, from: 0, to: i64::MAX }
    }
}

/// Writes the parts one after another into `out`, copying the video and sound as they are.
/// A part can only begin at a picture the video can start from, so it begins at the last one
/// at or before `from` (there is one every second). Gives the new video's length.
pub fn join(parts: &[Part], out: &Path) -> Result<i64> {
    join_with_sound(parts, &[], out)
}

/// The same for pieces of a recording, whose sound is in files of plain samples beside each
/// (see `tape`): it is compressed here, in one go from the first piece to the last.
pub fn join_with_sound(parts: &[Part], sounds: &[Vec<PathBuf>], out: &Path) -> Result<i64> {
    let samples = |t: i64| (t as f64 * super::audio::RATE as f64 / SECOND as f64).round() as i64;
    let tracks = sounds.first().map_or(0, |s| s.len());
    let mut heard = 0i64;
    let mut pcm = vec![[0i16; 2]; 4800];
    unsafe {
        let mut added: Vec<u32> = Vec::new();
        let mut writer: Option<(IMFSinkWriter, Vec<Option<u32>>)> = None;
        // Which streams hold pictures: a part is timed from its first picture.
        let mut pictures: Vec<bool> = Vec::new();
        let mut offset = 0i64;
        for (number, part) in parts.iter().enumerate() {
            let tapes: Vec<Option<std::fs::File>> = (0..tracks).map(|t| sounds[number].get(t).and_then(|p| std::fs::File::open(p).ok())).collect();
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
                for _ in 0..tracks {
                    added.push(super::save::add_sound(&w)?);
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
            // Sound up to a moment of the new video, from the piece it belongs to.
            let mut sound = |upto: i64, base: i64, heard: &mut i64| -> Result<()> {
                while *heard < samples(upto) && !added.is_empty() {
                    let n = (samples(upto) - *heard).min(4800) as usize;
                    for (stream, tape) in added.iter().zip(&tapes) {
                        match tape {
                            Some(tape) => super::tape::read(tape, samples(base) + *heard - samples(offset), &mut pcm[..n]),
                            None => pcm[..n].fill([0; 2]),
                        }
                        super::save::write_sound(w, *stream, &pcm[..n], *heard * SECOND / super::audio::RATE as i64)?;
                    }
                    *heard += n as i64;
                }
                Ok(())
            };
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
                    sound(new, base, &mut heard)?;
                }
            }
            sound(end, base.unwrap_or(0), &mut heard)?;
            offset = end.max(offset);
        }
        let Some((w, _)) = writer else { return Err(windows::core::Error::empty()) };
        w.Finalize()?;
        Ok(offset)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missed_pictures_dont_slow_a_videos_beat() {
        let at = |fps: f64, skip: fn(i64) -> bool| (0..100).filter(|n| !skip(*n)).map(|n| (n as f64 * SECOND as f64 / fps) as i64).collect::<Vec<_>>();
        assert_eq!(beat_of(at(60.0, |_| false)), (60, 1));
        assert_eq!(beat_of(at(60.0, |n| n % 5 == 2)), (60, 1));
        assert_eq!(beat_of(at(59.94, |_| false)), (60_000, 1001));
        assert_eq!(beat_of(at(30.0, |n| n % 7 == 2)), (30, 1));
        assert_eq!(beat_of(at(90.0, |_| false)), (90, 1));
        assert_eq!(beat_of(vec![0]), (60, 1));
    }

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
        let mut kinds = Vec::new();
        while let Ok(kind) = r.GetNativeMediaType(count, 0) {
            kinds.push(if kind.GetGUID(&MF_MT_MAJOR_TYPE).is_ok_and(|g| g == MFMediaType_Video) { "pictures" } else { "sound" });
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
        Ok(seen.iter().enumerate().map(|(i, (n, from, to, sum))| format!("{}: {n} samples, {from}..{to}, lasting {sum} in all", kinds[i])).collect::<Vec<_>>().join("\n"))
    }
}

/// How a length reads: "0:42", "12:05".
pub fn clock(length: i64) -> String {
    let secs = (length + SECOND / 2) / SECOND;
    format!("{}:{:02}", secs / 60, secs % 60)
}
