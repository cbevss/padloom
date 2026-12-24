//! Reading a video's pictures: forwards one after another, or the one on screen at a moment.

use super::video::SECOND;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING, Result};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const ENDED: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;

/// A picture's dots as the reader has them: blue, green, red and nothing, row by row.
pub struct Dots<'a> {
    pub w: usize,
    pub h: usize,
    bytes: &'a [u8],
    row: usize,
    /// The rows run from the bottom up.
    up: bool,
    /// How many rows there are, which can be more than are shown.
    rows: usize,
}

impl<'a> Dots<'a> {
    /// Rows from the top down with nothing between them.
    #[cfg(test)]
    pub fn new(bytes: &'a [u8], w: usize, h: usize) -> Self {
        assert!(bytes.len() >= w * h * 4);
        Self { w, h, bytes, row: w * 4, up: false, rows: h }
    }

    /// One row, `w` dots of four bytes. Black where the picture was cut short.
    pub fn line(&self, y: usize) -> &'a [u8] {
        static NONE: [u8; 4 * 8192] = [0; 4 * 8192];
        let y = y.min(self.h.saturating_sub(1));
        let from = if self.up { self.rows - 1 - y } else { y } * self.row;
        self.bytes.get(from..from + self.w * 4).unwrap_or(&NONE[..self.w * 4])
    }
}

/// A picture read from a video, still where Windows put it.
struct Held {
    sample: IMFSample,
    at: i64,
    lasts: i64,
}

/// A video open for its pictures.
pub struct Reel {
    r: IMFSourceReader,
    size: (usize, usize),
    shown: (usize, usize),
    stride: i32,
    pub length: i64,
    /// How long one picture lasts.
    pub step: i64,
    held: Option<Held>,
    /// The picture after it, read already: it says how long the one held stays on screen.
    ahead: Option<Held>,
    ended: bool,
}

// Windows' readers may be used from any thread; each is only ever used from one at a time.
unsafe impl Send for Reel {}

impl Reel {
    pub fn open(path: &Path) -> Result<Self> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?;
            r.SetStreamSelection(ALL, false)?;
            r.SetStreamSelection(VIDEO, true)?;
            let native = r.GetNativeMediaType(VIDEO, 0)?;
            let want = MFCreateMediaType()?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            r.SetCurrentMediaType(VIDEO, None, &want)?;
            let length = u64::try_from(&r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?).unwrap_or(0) as i64;
            let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            let step = if rate >> 32 > 0 { (SECOND as u64 * (rate as u32 as u64) / (rate >> 32)) as i64 } else { SECOND / 60 };
            let mut reel = Self { r, size: (0, 0), shown: (0, 0), stride: 0, length, step: step.clamp(SECOND / 480, SECOND / 5), held: None, ahead: None, ended: false };
            reel.measure()?;
            Ok(reel)
        }
    }

    /// The size of the pictures, which is only settled once some have been read.
    fn measure(&mut self) -> Result<()> {
        unsafe {
            let kind = self.r.GetCurrentMediaType(VIDEO)?;
            let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (w, h) = ((size >> 32) as usize, size as u32 as usize);
            // They come a few dots bigger than the video, rounded up to whole blocks.
            let real = self.r.GetNativeMediaType(VIDEO, 0).and_then(|k| k.GetUINT64(&MF_MT_FRAME_SIZE)).unwrap_or(size);
            self.size = (w, h);
            self.shown = (((real >> 32) as usize).clamp(1, w.clamp(1, 8192)), (real as u32 as usize).clamp(1, h.max(1)));
            self.stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
            Ok(())
        }
    }

    pub fn shown(&self) -> (usize, usize) {
        self.shown
    }

    /// Moves on to the next picture. False at the end, where the last one stays.
    pub fn next(&mut self) -> Result<bool> {
        if self.ahead.is_none() {
            self.ahead = self.read()?;
        }
        let Some(next) = self.ahead.take() else { return Ok(false) };
        self.held = Some(next);
        self.ahead = self.read()?;
        if let (Some(held), Some(ahead)) = (&mut self.held, &self.ahead) {
            held.lasts = (ahead.at - held.at).max(1);
        }
        Ok(true)
    }

    fn read(&mut self) -> Result<Option<Held>> {
        if self.ended {
            return Ok(None);
        }
        unsafe {
            // A read can come back empty while the decoder gets going.
            for _ in 0..200 {
                let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
                self.r.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.measure()?;
                }
                if let Some(sample) = sample {
                    let lasts = sample.GetSampleDuration().unwrap_or(0);
                    return Ok(Some(Held { sample, at, lasts: if lasts > 0 { lasts } else { self.step } }));
                }
                if flags & ENDED != 0 {
                    self.ended = true;
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }

    /// Jumps to the last picture a video can start from at or before `at`, and reads it.
    pub fn jump(&mut self, at: i64) -> Result<bool> {
        unsafe { self.r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at.max(0)))? };
        self.ended = false;
        self.ahead = None;
        let was = self.held.take();
        let got = self.next()?;
        if !got {
            self.held = was;
        }
        Ok(got)
    }

    /// Goes to the picture on screen at `at`. `enough` is asked along the way and can stop it.
    pub fn go(&mut self, at: i64, enough: &dyn Fn() -> bool) -> Result<bool> {
        let at = at.max(0);
        // A little further on, reading along is quicker than jumping.
        let near = self.held.as_ref().is_some_and(|h| h.at <= at && at - h.at < SECOND * 3 / 2);
        if !near && !self.jump(at)? {
            // Past the last picture a video can start from there can be nothing: step back.
            self.jump((at - 2 * SECOND).max(0))?;
        }
        while self.held.as_ref().is_some_and(|h| h.at + h.lasts <= at) && !enough() {
            if !self.next()? {
                break;
            }
        }
        Ok(self.held.is_some())
    }

    /// When the picture held is from, and how long it lasts.
    pub fn at(&self) -> Option<(i64, i64)> {
        self.held.as_ref().map(|h| (h.at, h.lasts))
    }

    /// Hands over the picture held.
    pub fn look<T>(&self, with: impl FnOnce(Dots) -> T) -> Result<T> {
        unsafe {
            let held = self.held.as_ref().ok_or_else(windows::core::Error::empty)?;
            let buffer = held.sample.ConvertToContiguousBuffer()?;
            let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let bytes = std::slice::from_raw_parts(data, len as usize);
            let out = with(Dots { w: self.shown.0, h: self.shown.1, bytes, row: self.stride.unsigned_abs() as usize, up: self.stride < 0, rows: self.size.1 });
            buffer.Unlock()?;
            Ok(out)
        }
    }
}

/// Small pictures from along a video, for a strip of them: `count` of them, `high` dots tall.
/// Each is handed to `each` with its place in the row as soon as it is made; false stops.
pub fn strip(path: &Path, count: usize, high: usize, mut each: impl FnMut(usize, usize, usize, Vec<u8>) -> bool) -> Result<()> {
    let mut reel = Reel::open(path)?;
    let mut painter = super::look::Painter::default();
    for i in 0..count {
        let at = (reel.length as f64 * (i as f64 + 0.5) / count as f64) as i64;
        if !reel.jump(at)? && reel.held.is_none() {
            continue;
        }
        let (w, h) = reel.shown();
        let wide = (w * high / h.max(1)).max(1);
        let small = reel.look(|dots| painter.small(&dots, wide, high))?;
        if !each(i, wide, high, small) {
            break;
        }
    }
    Ok(())
}
