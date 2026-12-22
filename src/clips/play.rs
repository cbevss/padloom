//! Playing a clip inside Padloom: its pictures, one at a time or at their own pace, and its
//! sound. Each player reads its file on threads of its own and hands the window the picture to
//! show, so the window never waits on the disk or the decoder.

use super::video::SECOND;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HSTRING, Result};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const ENDED: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;

/// A picture to show: red, green, blue, alpha for each dot, and when in the clip it is from.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

enum Cmd {
    Seek(i64),
    Step(i32),
    Play,
    Pause,
}

struct Shared {
    cmds: Mutex<Vec<Cmd>>,
    frame: Mutex<Option<Frame>>,
    /// When the picture showing is from, and how long the clip is; both in 100-nanosecond steps.
    at: AtomicI64,
    length: AtomicI64,
    /// How long one picture lasts.
    step: AtomicI64,
    playing: AtomicBool,
    muted: AtomicBool,
    stop: AtomicBool,
    /// Sound follows these: a new number means "start again from `sound_from`".
    sound_run: AtomicU64,
    sound_from: AtomicI64,
    /// When the window last drew this player, in milliseconds since it opened.
    seen: AtomicU64,
    opened: Instant,
    repaint: Box<dyn Fn() + Send + Sync>,
}

/// A clip open for playing. Dropping it closes the file.
pub struct Player {
    shared: Arc<Shared>,
}

impl Player {
    /// Opens a clip and shows its first picture. `repaint` is called whenever there is a new one.
    pub fn open(path: &Path, muted: bool, repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            cmds: Mutex::new(vec![Cmd::Seek(0)]),
            frame: Mutex::new(None),
            at: AtomicI64::new(0),
            length: AtomicI64::new(0),
            step: AtomicI64::new(SECOND / 60),
            playing: AtomicBool::new(false),
            muted: AtomicBool::new(muted),
            stop: AtomicBool::new(false),
            sound_run: AtomicU64::new(0),
            sound_from: AtomicI64::new(0),
            seen: AtomicU64::new(0),
            opened: Instant::now(),
            repaint: Box::new(repaint),
        });
        for (name, sound) in [("padloom-play", false), ("padloom-play-sound", true)] {
            let (s, p) = (shared.clone(), path.to_path_buf());
            let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
                let _ = super::video::start_media();
                let _ = if sound { sounds(&s, &p) } else { pictures(&s, &p) };
                s.playing.store(false, Ordering::Release);
            });
        }
        Self { shared }
    }

    fn send(&self, cmd: Cmd) {
        self.shared.cmds.lock().unwrap_or_else(|e| e.into_inner()).push(cmd);
    }

    /// Shows the picture at a moment, and stops there.
    pub fn seek(&self, at: i64) {
        self.send(Cmd::Seek(at.clamp(0, self.length())));
    }

    /// Moves one picture on (1) or back (-1), and stops there.
    pub fn step(&self, by: i32) {
        self.send(Cmd::Step(by));
    }

    pub fn play(&self) {
        self.shared.seen.store(self.shared.opened.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.send(Cmd::Play);
    }

    pub fn pause(&self) {
        self.send(Cmd::Pause);
    }

    pub fn playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }

    pub fn position(&self) -> i64 {
        self.shared.at.load(Ordering::Acquire)
    }

    pub fn length(&self) -> i64 {
        self.shared.length.load(Ordering::Acquire)
    }

    /// How long one picture lasts.
    pub fn frame_length(&self) -> i64 {
        self.shared.step.load(Ordering::Acquire).max(1)
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    /// The newest picture, if there is one the window hasn't taken yet. Asking also tells the
    /// player it is still on show: one nobody has drawn for a second stops playing, so a clip
    /// doesn't play on unseen after its page is left.
    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.seen.store(self.shared.opened.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.shared.frame.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

fn open(path: &Path) -> Result<IMFSourceReader> {
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)
    }
}

/// One picture as the reader hands it over, and when it is from and how long it lasts.
struct Read {
    sample: IMFSample,
    at: i64,
    lasts: i64,
}

fn read(r: &IMFSourceReader, stream: u32) -> Result<Option<Read>> {
    unsafe {
        // A read can come back empty while the decoder gets going.
        for _ in 0..200 {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            r.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            if let Some(sample) = sample {
                let lasts = sample.GetSampleDuration().unwrap_or(0);
                return Ok(Some(Read { sample, at, lasts }));
            }
            if flags & ENDED != 0 {
                return Ok(None);
            }
        }
        Ok(None)
    }
}

/// Makes a picture the window can show, no wider than 1280 dots (every second or third dot of
/// a bigger one is plenty for a preview and far lighter to draw).
fn picture(r: &IMFSourceReader, read: &Read) -> Result<Frame> {
    unsafe {
        let kind = r.GetCurrentMediaType(VIDEO)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, size as u32 as usize);
        // The pictures come a few dots bigger than the video, rounded up to whole blocks:
        // only the video's own size is shown.
        let real = r.GetNativeMediaType(VIDEO, 0).and_then(|k| k.GetUINT64(&MF_MT_FRAME_SIZE)).unwrap_or(size);
        let real = (((real >> 32) as usize).clamp(1, w.max(1)), (real as u32 as usize).clamp(1, h.max(1)));
        let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
        let buffer = read.sample.ConvertToContiguousBuffer()?;
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut data, None, Some(&mut len))?;
        let bytes = std::slice::from_raw_parts(data, len as usize);
        let frame = shrink(bytes, h, stride, real);
        buffer.Unlock()?;
        Ok(frame)
    }
}

/// Blue-green-red rows, top-down or bottom-up, to a red-green-blue picture of every `k`th dot.
/// `h` is how many rows there are; `show` is the width and height of the part to show.
fn shrink(bytes: &[u8], h: usize, stride: i32, show: (usize, usize)) -> Frame {
    let k = show.0.div_ceil(1280).max(1);
    let (ow, oh) = ((show.0 / k).max(1), (show.1 / k).max(1));
    let row = stride.unsigned_abs() as usize;
    let mut rgba = Vec::with_capacity(ow * oh * 4);
    for y in 0..oh {
        let line = y * k;
        let from = if stride < 0 { (h - 1 - line) * row } else { line * row };
        for x in 0..ow {
            match bytes.get(from + x * k * 4..from + x * k * 4 + 3) {
                Some(p) => rgba.extend([p[2], p[1], p[0], 255]),
                None => rgba.extend([0, 0, 0, 255]),
            }
        }
    }
    Frame { w: ow, h: oh, rgba }
}

fn pictures(s: &Shared, path: &Path) -> Result<()> {
    unsafe {
        let r = open(path)?;
        r.SetStreamSelection(ALL, false)?;
        r.SetStreamSelection(VIDEO, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(VIDEO, None, &want)?;
        let length = u64::try_from(&r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?).unwrap_or(0) as i64;
        s.length.store(length, Ordering::Release);
        let show = |read: &Read| {
            if let Ok(frame) = picture(&r, read) {
                *s.frame.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
            }
            s.at.store(read.at, Ordering::Release);
            if read.lasts > 0 {
                s.step.store(read.lasts, Ordering::Release);
            }
            (s.repaint)();
        };
        // Goes to the picture that is on screen at `at`: the reader can only jump to a picture
        // a video can start from, so it reads on from there to the one wanted.
        let seek = |at: i64| -> Result<()> {
            r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at))?;
            let mut last = None;
            while let Some(read) = read(&r, VIDEO)? {
                let covers = read.at + read.lasts.max(1) > at;
                last = Some(read);
                if covers || s.stop.load(Ordering::Relaxed) {
                    break;
                }
            }
            if let Some(read) = &last {
                show(read);
            }
            Ok(())
        };
        // While playing: the clock's time and the clip's time when playing began.
        let mut run: Option<(Instant, i64)> = None;
        while !s.stop.load(Ordering::Acquire) {
            let mut cmds = std::mem::take(&mut *s.cmds.lock().unwrap_or_else(|e| e.into_inner()));
            // Dragging along the bar asks for many moments: only the last one matters.
            if let Some(last) = cmds.iter().rposition(|c| matches!(c, Cmd::Seek(_))) {
                cmds.drain(..last);
            }
            for cmd in cmds {
                let stop_playing = |run: &mut Option<(Instant, i64)>| {
                    *run = None;
                    s.playing.store(false, Ordering::Release);
                };
                match cmd {
                    Cmd::Seek(at) => {
                        stop_playing(&mut run);
                        seek(at)?;
                    }
                    Cmd::Step(by) => {
                        stop_playing(&mut run);
                        if by > 0 {
                            if let Some(read) = read(&r, VIDEO)? {
                                show(&read);
                            }
                        } else {
                            seek((s.at.load(Ordering::Acquire) - 1).max(0))?;
                        }
                    }
                    Cmd::Pause => stop_playing(&mut run),
                    Cmd::Play => {
                        let mut from = s.at.load(Ordering::Acquire);
                        // Play at the end starts again from the beginning.
                        if from + 2 * s.step.load(Ordering::Acquire) >= length {
                            seek(0)?;
                            from = 0;
                        }
                        s.sound_from.store(from, Ordering::Release);
                        s.sound_run.fetch_add(1, Ordering::AcqRel);
                        s.playing.store(true, Ordering::Release);
                        run = Some((Instant::now(), from));
                    }
                }
            }
            let Some((began, from)) = run else {
                std::thread::sleep(Duration::from_millis(8));
                continue;
            };
            if (s.opened.elapsed().as_millis() as u64).saturating_sub(s.seen.load(Ordering::Relaxed)) > 1000 {
                run = None;
                s.playing.store(false, Ordering::Release);
                continue;
            }
            let Some(next) = read(&r, VIDEO)? else {
                run = None;
                s.playing.store(false, Ordering::Release);
                (s.repaint)();
                continue;
            };
            let due = began + Duration::from_nanos((next.at - from).max(0) as u64 * 100);
            let now = Instant::now();
            if due > now {
                std::thread::sleep((due - now).min(Duration::from_millis(250)));
            } else if now - due > Duration::from_millis(120) {
                // Running late: this picture is skipped to catch up with the clock.
                s.at.store(next.at, Ordering::Release);
                continue;
            }
            show(&next);
        }
        Ok(())
    }
}

/// Plays the clip's first sound track through the PC's speakers or headset, in step with the
/// pictures: it starts again from wherever the pictures say whenever they start playing.
fn sounds(s: &Shared, path: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let r = open(path)?;
        r.SetStreamSelection(ALL, false)?;
        // A clip recorded without sound has no track to select, and this ends here.
        r.SetStreamSelection(AUDIO, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        want.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        r.SetCurrentMediaType(AUDIO, None, &want)?;
        let kind = r.GetCurrentMediaType(AUDIO)?;
        let (rate, channels) = (kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as u16);
        let block = channels as usize * 2;
        let format = WAVEFORMATEX { wFormatTag: 1, nChannels: channels, nSamplesPerSec: rate, nAvgBytesPerSec: rate * block as u32, nBlockAlign: block as u16, wBitsPerSample: 16, cbSize: 0 };

        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        // Windows turns the clip's sound into whatever the speakers take.
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &format, None)?;
        let room = client.GetBufferSize()? as usize;
        let render: IAudioRenderClient = client.GetService()?;

        let mut run = 0u64;
        let mut going = false;
        // Sound read from the file and not yet handed to Windows.
        let mut ready: Vec<u8> = Vec::new();
        let mut ended = false;
        while !s.stop.load(Ordering::Acquire) {
            let playing = s.playing.load(Ordering::Acquire);
            let asked = s.sound_run.load(Ordering::Acquire);
            if !playing {
                if going {
                    let _ = client.Stop();
                    going = false;
                }
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            if asked != run || !going {
                run = asked;
                let from = s.sound_from.load(Ordering::Acquire);
                let _ = client.Stop();
                let _ = client.Reset();
                r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(from))?;
                ready.clear();
                ended = false;
                // The reader starts a little before the moment asked for: that much is dropped.
                if let Some(first) = read(&r, AUDIO)? {
                    let early = ((from - first.at).max(0) as u64 * rate as u64 / SECOND as u64) as usize * block;
                    ready.extend(bytes_of(&first.sample)?.into_iter().skip(early));
                }
                client.Start()?;
                going = true;
            }
            while !ended && ready.len() < room * block {
                match read(&r, AUDIO)? {
                    Some(more) => ready.extend(bytes_of(&more.sample)?),
                    None => ended = true,
                }
            }
            let free = room.saturating_sub(client.GetCurrentPadding()? as usize);
            let frames = free.min(ready.len() / block);
            if frames > 0 {
                let to = render.GetBuffer(frames as u32)?;
                let n = frames * block;
                if s.muted.load(Ordering::Relaxed) {
                    std::ptr::write_bytes(to, 0, n);
                } else {
                    std::ptr::copy_nonoverlapping(ready.as_ptr(), to, n);
                }
                render.ReleaseBuffer(frames as u32, 0)?;
                ready.drain(..n);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = client.Stop();
        Ok(())
    }
}

fn bytes_of(sample: &IMFSample) -> Result<Vec<u8>> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        buffer.Lock(&mut data, None, Some(&mut len))?;
        let out = std::slice::from_raw_parts(data, len as usize).to_vec();
        buffer.Unlock()?;
        Ok(out)
    }
}

/// How a moment in a clip reads to the hundredth of a second: "0:04.25".
pub fn clock(at: i64) -> String {
    let hundredths = (at.max(0) + SECOND / 200) / (SECOND / 100);
    format!("{}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_picture_is_shown_smaller_and_the_right_way_up() {
        // Four dots by two, blue-green-red: the top row red, the bottom row blue.
        let top = [0u8, 0, 255, 0].repeat(4);
        let bottom = [255u8, 0, 0, 0].repeat(4);
        let down = shrink(&[top.clone(), bottom.clone()].concat(), 2, 16, (4, 2));
        assert_eq!((down.w, down.h, &down.rgba[..4], &down.rgba[16..20]), (4, 2, &[255, 0, 0, 255][..], &[0, 0, 255, 255][..]));
        // The same picture stored from the bottom row up.
        let up = shrink(&[bottom, top.clone()].concat(), 2, -16, (4, 2));
        assert_eq!(up.rgba, down.rgba);
        // A picture 2600 wide is shown at every third dot.
        let wide = shrink(&vec![7u8; 2600 * 3 * 4], 3, 2600 * 4, (2600, 3));
        assert_eq!((wide.w, wide.h), (866, 1));
        // Rows that are cut short come out black, not as a crash.
        assert_eq!(shrink(&[1, 2, 3, 4], 2, 8, (2, 2)).rgba.len(), 16);
        // Only the part to show is kept: the top-left dot of a padded picture.
        let part = shrink(&[top.clone(), top].concat(), 2, 16, (1, 1));
        assert_eq!((part.w, part.h, part.rgba), (1, 1, vec![255, 0, 0, 255]));
    }

    #[test]
    fn a_moment_reads_to_the_hundredth() {
        assert_eq!(clock(0), "0:00.00");
        assert_eq!(clock(42_500_000), "0:04.25");
        assert_eq!(clock(725 * SECOND + SECOND / 2), "12:05.50");
    }
}
