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

/// What a video is: how long, and how big its pictures are.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Info {
    /// In 100-nanosecond steps.
    pub length: i64,
    pub w: u32,
    pub h: u32,
}

pub fn info(path: &Path) -> Result<Info> {
    unsafe {
        let r = reader(path, false)?;
        let length = u64::try_from(&r.GetPresentationAttribute(SOURCE, &MF_PD_DURATION)?).unwrap_or(0) as i64;
        let size = r.GetNativeMediaType(VIDEO, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
        Ok(Info { length, w: (size >> 32) as u32, h: size as u32 })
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
                if s >= map.len() {
                    break;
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

/// How a length reads: "0:42", "12:05".
pub fn clock(length: i64) -> String {
    let secs = (length + SECOND / 2) / SECOND;
    format!("{}:{:02}", secs / 60, secs % 60)
}
