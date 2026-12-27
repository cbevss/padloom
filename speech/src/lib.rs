//! Writes down speech with whisper.cpp, which is built into Padloom and runs on this PC's processor.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

type Going = unsafe extern "C" fn(*mut c_void, f32) -> bool;
type Heard = unsafe extern "C" fn(*mut c_void, c_int, f32, *const c_char, usize, i64, i64, i64, f32);

unsafe extern "C" {
    fn padloom_ear_open(path: *const c_char, size: c_int, threads: c_int) -> *mut Raw;
    fn padloom_ear_close(ear: *mut Raw);
    fn padloom_ear_give_way(on: bool);
    fn padloom_ear_tongues() -> c_int;
    fn padloom_ear_tongue(n: c_int) -> *const c_char;
    fn padloom_ear_which(ear: *mut Raw, pcm: *const f32, length: c_int, odds: *mut f32) -> bool;
    #[allow(clippy::too_many_arguments)]
    fn padloom_ear_hear(ear: *mut Raw, pcm: *const f32, length: c_int, hint: *const c_char, tongue: *const c_char, beams: c_int, who: *mut c_void, going: Going, heard: Heard) -> c_int;
}

/// Which model a file holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Base,
    Small,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// The processor lacks the instructions this is made with.
    TooOld,
    /// The model's file is not there, is broken, or there is no memory for it.
    Model,
    /// It gave up part of the way.
    Hearing,
}

/// A piece of a word.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    /// Which sentence it is in.
    pub sentence: usize,
    /// How likely it is that nobody said anything in that sentence.
    pub silent: f32,
    /// Not always whole letters: some are written in two pieces.
    pub text: Vec<u8>,
    /// About when it is said, in hundredths of a second.
    pub from: i64,
    pub to: i64,
    /// When it was made out, which is most of the way through it. Less than 0 when that isn't
    /// known.
    pub at: i64,
    /// How sure it is, 0 to 1.
    pub sure: f32,
}

/// An open speech model.
pub struct Ear(*mut Raw);

// It is only ever used by the one that holds it.
unsafe impl Send for Ear {}

impl Drop for Ear {
    fn drop(&mut self) {
        unsafe { padloom_ear_close(self.0) }
    }
}

/// Whether this PC's processor can run it.
pub fn able() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// Whether listening gives way to everything else this PC does. The thread that listens calls it,
/// and can change it while `Ear::hear` asks whether to go on.
pub fn give_way(on: bool) {
    unsafe { padloom_ear_give_way(on) }
}

/// The languages there are, as their short names ("en", "de"), in the order `Ear::which` has them.
pub fn tongues() -> Vec<&'static str> {
    (0..unsafe { padloom_ear_tongues() }).map(|n| unsafe { CStr::from_ptr(padloom_ear_tongue(n)) }.to_str().unwrap_or("")).collect()
}

struct Watch<'a> {
    going: &'a mut dyn FnMut(f32) -> bool,
    pieces: Vec<Piece>,
}

unsafe extern "C" fn going(who: *mut c_void, part: f32) -> bool {
    let w = unsafe { &mut *who.cast::<Watch>() };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (w.going)(part))).unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn heard(who: *mut c_void, sentence: c_int, silent: f32, text: *const c_char, length: usize, from: i64, to: i64, at: i64, sure: f32) {
    let w = unsafe { &mut *who.cast::<Watch>() };
    let text = unsafe { std::slice::from_raw_parts(text.cast::<u8>(), length) }.to_vec();
    w.pieces.push(Piece { sentence: sentence.max(0) as usize, silent, text, from, to, at, sure });
}

impl Ear {
    pub fn open(model: &Path, size: Size, threads: usize) -> Result<Self, Trouble> {
        if !able() {
            return Err(Trouble::TooOld);
        }
        let path = model.to_str().and_then(|p| CString::new(p).ok()).ok_or(Trouble::Model)?;
        let ear = unsafe { padloom_ear_open(path.as_ptr(), size as c_int, threads.clamp(1, 64) as c_int) };
        if ear.is_null() { Err(Trouble::Model) } else { Ok(Self(ear)) }
    }

    /// How likely it is that each language is the one spoken, from the first half a minute of 16
    /// kHz sound.
    pub fn which(&mut self, pcm: &[f32]) -> Result<Vec<f32>, Trouble> {
        let mut odds = vec![0.0; unsafe { padloom_ear_tongues() } as usize];
        let pcm = &pcm[..pcm.len().min(30 * 16_000)];
        if unsafe { padloom_ear_which(self.0, pcm.as_ptr(), pcm.len() as c_int, odds.as_mut_ptr()) } { Ok(odds) } else { Err(Trouble::Hearing) }
    }

    /// Writes down 16 kHz sound. `going` is told how far along it is, and says whether to go on:
    /// when it doesn't, nothing is written.
    pub fn hear(&mut self, pcm: &[f32], hint: &str, tongue: &str, beams: usize, on: &mut dyn FnMut(f32) -> bool) -> Result<Vec<Piece>, Trouble> {
        let text = |t: &str| CString::new(t.replace('\0', "")).unwrap_or_default();
        let (hint, tongue) = (text(hint), text(tongue));
        let length = c_int::try_from(pcm.len()).map_err(|_| Trouble::Hearing)?;
        let mut watch = Watch { going: on, pieces: Vec::new() };
        let r = unsafe { padloom_ear_hear(self.0, pcm.as_ptr(), length, hint.as_ptr(), tongue.as_ptr(), beams.clamp(1, 8) as c_int, (&raw mut watch).cast(), going, heard) };
        match r {
            0 => Ok(watch.pieces),
            1 => Ok(Vec::new()),
            _ => Err(Trouble::Hearing),
        }
    }
}
