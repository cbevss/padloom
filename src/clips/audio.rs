//! The PC's sound, as it goes to the speakers or headset: what Windows calls loopback. It is
//! handed on as 16-bit left and right samples, with silence filled in wherever nothing played,
//! so it runs in step with the clock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::Result;

/// A run of sound and when it was heard: left and right in turn, at [`RATE`].
pub struct Chunk {
    pub when: Instant,
    pub pcm: Vec<i16>,
}

/// Listening to the PC's sound; dropping it stops.
pub struct Listener {
    stop: Arc<AtomicBool>,
    pub chunks: Receiver<Chunk>,
}

impl Listener {
    /// Listens to what the PC plays, or with `mic` to the microphone Windows uses by default.
    pub fn start(mic: bool) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, chunks) = channel();
        let flag = stop.clone();
        let _ = std::thread::Builder::new().name("padloom-clip-sound".into()).spawn(move || {
            // The sound device can go away (a headset switched off): it is opened again.
            while !flag.load(Ordering::Relaxed) {
                let _ = listen(&tx, &flag, mic);
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Self { stop, chunks }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Makes left and right 16-bit samples of what Windows hands over, whatever its layout.
pub fn to_stereo(data: &[u8], channels: usize, bytes: usize, float: bool, out: &mut Vec<i16>) {
    let one = |b: &[u8]| -> i16 {
        match (float, bytes) {
            (true, 4) => (f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0) * 32767.0) as i16,
            (false, 2) => i16::from_le_bytes([b[0], b[1]]),
            (false, 3) => i16::from_le_bytes([b[1], b[2]]),
            (false, 4) => i16::from_le_bytes([b[2], b[3]]),
            _ => 0,
        }
    };
    for frame in data.chunks_exact(channels.max(1) * bytes) {
        let left = one(&frame[..bytes]);
        let right = if channels > 1 { one(&frame[bytes..2 * bytes]) } else { left };
        out.extend([left, right]);
    }
}

/// The rate sound is handed on at, whatever the device runs at: the one video sound is made at.
pub const RATE: u32 = 48_000;

/// Turns sound at one rate into sound at `RATE`, a run at a time, by drawing a line between
/// neighbouring samples.
pub struct Resampler {
    /// Input samples for each output sample.
    step: f64,
    /// Where the next output sample falls, counted in input samples from the last one kept.
    at: f64,
    last: [i16; 2],
}

impl Resampler {
    pub fn new(from: u32) -> Self {
        Self { step: from as f64 / RATE as f64, at: 1.0, last: [0, 0] }
    }

    pub fn run(&mut self, pcm: &[i16]) -> Vec<i16> {
        if self.step == 1.0 {
            return pcm.to_vec();
        }
        let frames = pcm.len() / 2;
        let mut out = Vec::with_capacity((frames as f64 / self.step) as usize * 2 + 4);
        // Sample -1 is the last of the run before; 0.. are this run's.
        let get = |i: i64, side: usize, last: &[i16; 2]| if i < 0 { last[side] } else { pcm[i as usize * 2 + side] } as f64;
        while self.at < frames as f64 {
            let (i, part) = ((self.at.floor() as i64) - 1, self.at.fract());
            for side in 0..2 {
                out.push((get(i, side, &self.last) * (1.0 - part) + get(i + 1, side, &self.last) * part) as i16);
            }
            self.at += self.step;
        }
        self.at -= frames as f64;
        if frames > 0 {
            self.last = [pcm[frames * 2 - 2], pcm[frames * 2 - 1]];
        }
        out
    }
}

fn listen(tx: &Sender<Chunk>, stop: &AtomicBool, mic: bool) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = if mic { devices.GetDefaultAudioEndpoint(eCapture, eCommunications)? } else { devices.GetDefaultAudioEndpoint(eRender, eConsole)? };
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let f = format.read_unaligned();
        let (channels, bytes) = (f.nChannels as usize, (f.wBitsPerSample / 8) as usize);
        let mut resample = Resampler::new(f.nSamplesPerSec);
        let rate = RATE;
        let float = match f.wFormatTag as u32 {
            3 => true,
            // The long form says which in a field of its own.
            0xFFFE => {
                let sub = std::ptr::addr_of!((*(format as *const WAVEFORMATEXTENSIBLE)).SubFormat).read_unaligned();
                sub == windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        };
        let started = client.Initialize(AUDCLNT_SHAREMODE_SHARED, if mic { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK }, 10_000_000, 0, format, None);
        CoTaskMemFree(Some(format as _));
        started?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let began = Instant::now();
        // Samples handed on so far, silence included.
        let mut sent = 0i64;
        let send = |pcm: Vec<i16>, sent: &mut i64| {
            let n = pcm.len() as i64 / 2;
            let ok = tx.send(Chunk { when: began + Duration::from_nanos((*sent as u64) * 1_000_000_000 / rate as u64), pcm }).is_ok();
            *sent += n;
            ok
        };
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            let mut got = Vec::new();
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    got.resize(got.len() + frames as usize * 2, 0);
                } else {
                    to_stereo(std::slice::from_raw_parts(data, frames as usize * channels * bytes), channels, bytes, float, &mut got);
                }
                capture.ReleaseBuffer(frames)?;
            }
            // Windows hands over nothing while nothing plays: the gap is filled with silence.
            let due = (began.elapsed().as_secs_f64() * rate as f64) as i64;
            let behind = due - sent - got.len() as i64 / 2;
            if behind > rate as i64 / 10 {
                let quiet = (behind - rate as i64 / 50) as usize;
                if !send(vec![0; quiet * 2], &mut sent) {
                    break;
                }
            }
            let got = resample.run(&got);
            if !got.is_empty() && !send(got, &mut sent) {
                break;
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_at_any_rate_comes_out_at_the_one_rate() {
        // A second at 96,000 comes out as a second at 48,000, however it is cut into runs.
        let mut r = Resampler::new(96_000);
        let ramp: Vec<i16> = (0..96_000).flat_map(|i| [(i % 1000) as i16, -((i % 1000) as i16)]).collect();
        let mut out = Vec::new();
        for run in ramp.chunks(2 * 441) {
            out.extend(r.run(run));
        }
        assert!((out.len() as i64 / 2 - 48_000).abs() <= 1, "{}", out.len() / 2);
        assert_eq!(out.len() % 2, 0);
        // Left and right stay apart, and the values follow the ramp.
        assert!(out.chunks(2).all(|f| f[0] >= 0 && f[1] <= 0));
        assert_eq!((out[200], out[201]), (200, -200));
        // 44,100 is stretched, and 48,000 is left as it is.
        let n = Resampler::new(44_100).run(&vec![0i16; 2 * 44_100]).len() / 2;
        assert!((n as i64 - 48_000).abs() <= 1);
        assert_eq!(Resampler::new(48_000).run(&[1, 2, 3, 4]), vec![1, 2, 3, 4]);
    }

    #[test]
    fn sound_of_any_layout_becomes_left_and_right() {
        let mut out = Vec::new();
        // Two channels of floats.
        let floats: Vec<u8> = [0.5f32, -0.5, 1.5, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        to_stereo(&floats, 2, 4, true, &mut out);
        assert_eq!(out, vec![16383, -16383, 32767, 0]);
        // One channel of 16-bit samples goes to both sides.
        out.clear();
        to_stereo(&[0x10, 0x00, 0xF0, 0xFF], 1, 2, false, &mut out);
        assert_eq!(out, vec![16, 16, -16, -16]);
        // Six channels: the front left and right are kept.
        out.clear();
        let six: Vec<u8> = [1i16, 2, 3, 4, 5, 6].iter().flat_map(|v| v.to_le_bytes()).collect();
        to_stereo(&six, 6, 2, false, &mut out);
        assert_eq!(out, vec![1, 2]);
    }
}
