//! The PC's sound, as it goes to the speakers or headset: what Windows calls loopback. It is
//! handed on as 16-bit left and right samples, with silence filled in wherever nothing played,
//! so it runs in step with the clock. Windows can also give one program's sound alone, or all
//! but that program's, which is how Discord is told apart from the game.

use super::tag::Voice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{Interface, Ref, Result, implement};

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
    /// Listens to what the PC plays, all of it or a part, or to the microphone Windows uses by
    /// default.
    pub fn start(what: Voice) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, chunks) = channel();
        let flag = stop.clone();
        let _ = std::thread::Builder::new().name("padloom-clip-sound".into()).spawn(move || {
            // The sound device can go away (a headset switched off): it is opened again.
            while !flag.load(Ordering::Relaxed) {
                let _ = match what {
                    Voice::All => listen(&tx, &flag, false),
                    Voice::Mic => listen(&tx, &flag, true),
                    // While Discord isn't running there is nothing of it to hear.
                    Voice::Discord => discord().map_or(Ok(()), |pid| listen_to(&tx, &flag, pid, true)),
                    // And nothing to leave out: Padloom, which is silent, is left out instead.
                    Voice::Rest => listen_to(&tx, &flag, discord().unwrap_or(std::process::id()), false),
                };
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
        let form = begin(&client, client.GetMixFormat()?, if mic { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK })?;
        hand_on(&client, form, tx, &|| !stop.load(Ordering::Relaxed))
    }
}

/// Sets a sound client up with a format Windows made, which is let go of.
unsafe fn begin(client: &IAudioClient, format: *mut WAVEFORMATEX, flags: u32) -> Result<Form> {
    unsafe {
        let f = format.read_unaligned();
        let float = match f.wFormatTag as u32 {
            3 => true,
            // The long form says which in a field of its own.
            0xFFFE => {
                let sub = std::ptr::addr_of!((*(format as *const WAVEFORMATEXTENSIBLE)).SubFormat).read_unaligned();
                sub == windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        };
        let started = client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, format, None);
        CoTaskMemFree(Some(format as _));
        started?;
        Ok(Form { rate: f.nSamplesPerSec, channels: f.nChannels as usize, bytes: (f.wBitsPerSample / 8) as usize, float })
    }
}

/// How the samples Windows hands over are laid out.
struct Form {
    rate: u32,
    channels: usize,
    bytes: usize,
    float: bool,
}

/// Hands on what a sound client hears for as long as `more` says to.
fn hand_on(client: &IAudioClient, form: Form, tx: &Sender<Chunk>, more: &dyn Fn() -> bool) -> Result<()> {
    let Form { channels, bytes, float, .. } = form;
    let mut resample = Resampler::new(form.rate);
    let rate = RATE;
    unsafe {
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
        while more() {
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

/// Told by Windows once it has a sound client ready.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// A sound client for what one program and those it started play (`only`), or for everything
/// but that. Windows 10 has had this since its 2020 version; before that it fails, and clips
/// have no track of Discord's own.
fn client_of(pid: u32, only: bool) -> Result<IAudioClient> {
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::Win32::System::Variant::VT_BLOB;
    let mode = if only { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE };
    let mut asked = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: mode } } };
    let blob = BLOB { cbSize: std::mem::size_of_val(&asked) as u32, pBlobData: (&raw mut asked).cast() };
    // What it points at is ours, so Windows must not be left to free it.
    let asked_for = std::mem::ManuallyDrop::new(PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: PROPVARIANT_0_0_0 { blob } }) } });
    let (tx, ready) = channel();
    let told: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
    unsafe {
        let going = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*asked_for), &told)?;
        // `asked` has to stay until it is done, so this waits for that however long it takes.
        let _ = ready.recv();
        let (mut how, mut made) = (windows::core::HRESULT(0), None);
        going.GetActivateResult(&mut how, &mut made)?;
        how.ok()?;
        made.ok_or_else(windows::core::Error::empty)?.cast()
    }
}

/// Listens to one program, or to everything else, until Discord is started or closed.
fn listen_to(tx: &Sender<Chunk>, stop: &AtomicBool, pid: u32, only: bool) -> Result<()> {
    let at_first = discord();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let client = client_of(pid, only)?;
        // In the form the speakers have it. Asked for in stereo, Windows folds a surround
        // device's channels together and it comes out four times as quiet as the rest.
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let speakers: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let form = begin(&client, speakers.GetMixFormat()?, AUDCLNT_STREAMFLAGS_LOOPBACK)?;
        hand_on(&client, form, tx, &|| !stop.load(Ordering::Relaxed) && discord() == at_first)
    }
}

/// The programs Discord runs as.
const DISCORD: [&str; 5] = ["discord.exe", "discordptb.exe", "discordcanary.exe", "discorddevelopment.exe", "vesktop.exe"];

/// Of the programs running (its number, that of the one that started it, its name), the Discord
/// that started all the others.
fn first_discord(running: &[(u32, u32, String)]) -> Option<u32> {
    let its = |name: &str| DISCORD.iter().any(|d| d.eq_ignore_ascii_case(name));
    running.iter().filter(|p| its(&p.2)).find(|p| !running.iter().any(|q| q.0 == p.1 && q.0 != p.0 && its(&q.2))).map(|p| p.0)
}

/// Discord, if it is running. Looked for every other second at most.
fn discord() -> Option<u32> {
    static SEEN: Mutex<Option<(Instant, Option<u32>)>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    match *seen {
        Some((when, pid)) if when.elapsed() < Duration::from_secs(2) => pid,
        _ => {
            let pid = first_discord(&crate::platform::running());
            *seen = Some((Instant::now(), pid));
            pid
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_discord_that_started_the_others_is_found() {
        let p = |pid, by, name: &str| (pid, by, name.to_string());
        let all = [p(4, 0, "System"), p(900, 4, "explorer.exe"), p(1210, 1200, "Discord.exe"), p(1200, 900, "Discord.exe"), p(1220, 1200, "Discord.exe"), p(1300, 900, "Game.exe")];
        assert_eq!(first_discord(&all), Some(1200));
        // Started by something that has gone since.
        assert_eq!(first_discord(&all[2..3]), Some(1210));
        assert_eq!(first_discord(&all[..2]), None);
    }

    /// Plays a hum far too soft to hear and listens for it in this program's own sound, and in
    /// everybody else's. Needs a PC with a sound device: `cargo test -- --ignored one_programs_sound`.
    #[test]
    #[ignore]
    fn one_programs_sound_is_told_apart() {
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let hum = std::thread::spawn(move || unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let form = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &form, None)?;
            let (render, room): (IAudioRenderClient, u32) = (client.GetService()?, client.GetBufferSize()?);
            client.Start()?;
            let mut n = 0u32;
            while !stop.load(Ordering::Relaxed) {
                let free = room - client.GetCurrentPadding()?;
                let to = render.GetBuffer(free)?.cast::<i16>();
                for i in 0..free {
                    // About -56 dB, at a pitch ears barely hear.
                    let v = ((n as f32 * 60.0 / RATE as f32 * std::f32::consts::TAU).sin() * 50.0) as i16;
                    to.add(i as usize * 2).write(v);
                    to.add(i as usize * 2 + 1).write(v);
                    n += 1;
                }
                render.ReleaseBuffer(free, 0)?;
                std::thread::sleep(Duration::from_millis(20));
            }
            client.Stop()
        });
        // How much of the hum is in what was heard.
        let heard = |how: &(dyn Fn(&Sender<Chunk>, &AtomicBool) -> Result<()> + Sync)| -> (f64, usize) {
            let (tx, chunks) = channel();
            let stop = AtomicBool::new(false);
            std::thread::scope(|s| {
                let hand = s.spawn(|| how(&tx, &stop));
                std::thread::sleep(Duration::from_millis(1500));
                stop.store(true, Ordering::Relaxed);
                hand.join().unwrap().unwrap();
            });
            let pcm: Vec<i16> = chunks.try_iter().flat_map(|c| c.pcm).collect();
            let (mut a, mut b) = (0f64, 0f64);
            for (i, f) in pcm.chunks_exact(2).enumerate() {
                let w = i as f64 * 60.0 / RATE as f64 * std::f64::consts::TAU;
                a += f[0] as f64 * w.sin();
                b += f[0] as f64 * w.cos();
            }
            let n = pcm.len() / 2;
            (a.hypot(b) * 2.0 / n.max(1) as f64, n)
        };
        std::thread::sleep(Duration::from_millis(300));
        let me = std::process::id();
        let (mine, others, all) = (heard(&|tx, stop| listen_to(tx, stop, me, true)), heard(&|tx, stop| listen_to(tx, stop, me, false)), heard(&|tx, stop| listen(tx, stop, false)));
        done.store(true, Ordering::Relaxed);
        hum.join().unwrap().unwrap();
        println!("own {mine:?}, others {others:?}, all {all:?}");
        assert!(mine.1 > RATE as usize && others.1 > RATE as usize, "a second and a half of each");
        // As loud as it is among everything else, however low the PC keeps this program.
        assert!(mine.0 > 1.0 && mine.0 > others.0 * 20.0);
        assert!((0.5..2.0).contains(&(mine.0 / all.0)), "{} and {}", mine.0, all.0);
    }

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
