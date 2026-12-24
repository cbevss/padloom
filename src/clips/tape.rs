//! The recording's sound, kept as one unbroken take. The pictures are recorded in short pieces,
//! each a video file of its own; compressed sound can't be cut up like that, since every file
//! would begin with a moment of silence and a clip would click wherever two pieces meet. So the
//! samples are kept as they are, in a plain file beside each piece, and only compressed once a
//! clip is saved, all in one go.

use super::audio::{Chunk, RATE};
use std::collections::VecDeque;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::path::Path;
use std::time::Instant;

/// One sound track of a recording.
pub struct Tape {
    /// Samples are counted from here.
    origin: Instant,
    /// Where the next run of sound carries on.
    next: Option<i64>,
    /// The files of the newest pieces and the sample each begins with. The one before the
    /// newest stays open a while: sound arrives a moment after it was heard.
    files: VecDeque<(i64, File)>,
}

/// How far a run of sound may seem to be from where it carries on before it is believed: the
/// clock it is timed by isn't exact, and a wrong guess would be heard as a click.
const SLACK: i64 = RATE as i64 / 40;

impl Tape {
    pub fn new(origin: Instant) -> Self {
        Self { origin, next: None, files: VecDeque::new() }
    }

    /// The sample heard at a moment.
    pub fn at(&self, when: Instant) -> i64 {
        let nanos = match when.checked_duration_since(self.origin) {
            Some(d) => d.as_nanos() as i64,
            None => -(self.origin.duration_since(when).as_nanos() as i64),
        };
        (nanos as f64 * RATE as f64 / 1e9).round() as i64
    }

    /// A new piece begins at `first`; its sound goes into `path` from here on. What was heard
    /// past that moment before the piece was ready is brought over from the one before.
    pub fn turn(&mut self, path: &Path, first: i64) -> std::io::Result<()> {
        let file = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
        if let (Some(next), Some((from, was))) = (self.next, self.files.back()) {
            if next > first && next - first < RATE as i64 {
                let mut over = vec![[0i16; 2]; (next - first) as usize];
                read(was, first - from, &mut over);
                write(&file, 0, over.as_flattened());
            }
        }
        self.files.push_back((first, file));
        while self.files.len() > 2 {
            self.files.pop_front();
        }
        Ok(())
    }

    /// Adds a run of sound: left and right in turn.
    pub fn put(&mut self, c: &Chunk) {
        let claimed = self.at(c.when);
        let mut at = match self.next {
            Some(next) if (claimed - next).abs() <= SLACK => next,
            _ => claimed,
        };
        let mut pcm = &c.pcm[..c.pcm.len() & !1];
        // Sound from before where it had got to has been heard already.
        if let Some(next) = self.next.filter(|n| at < *n) {
            pcm = &pcm[((next - at) as usize * 2).min(pcm.len())..];
            at = next;
        }
        self.next = Some(at + pcm.len() as i64 / 2);
        // Each sample goes to the piece it was heard in.
        for (i, (first, file)) in self.files.iter().enumerate() {
            let ends = self.files.get(i + 1).map_or(i64::MAX, |f| f.0);
            let (a, b) = (at.max(*first), (at + pcm.len() as i64 / 2).min(ends));
            if a < b {
                write(file, a - first, &pcm[(a - at) as usize * 2..(b - at) as usize * 2]);
            }
        }
    }
}

fn write(file: &File, at: i64, pcm: &[i16]) {
    // Two bytes a sample, whatever they say.
    let bytes = unsafe { std::slice::from_raw_parts(pcm.as_ptr().cast::<u8>(), pcm.len() * 2) };
    let mut done = 0;
    while done < bytes.len() {
        match file.seek_write(&bytes[done..], at as u64 * 4 + done as u64) {
            Ok(n) if n > 0 => done += n,
            _ => break,
        }
    }
}

/// Reads samples from a piece's sound: silence where there is none.
pub fn read(file: &File, from: i64, out: &mut [[i16; 2]]) {
    out.fill([0; 2]);
    let skip = (-from).clamp(0, out.len() as i64) as usize;
    let into = &mut out[skip..];
    let bytes = unsafe { std::slice::from_raw_parts_mut(into.as_mut_ptr().cast::<u8>(), into.len() * 4) };
    let mut done = 0;
    while done < bytes.len() {
        match file.seek_read(&mut bytes[done..], from.max(0) as u64 * 4 + done as u64) {
            Ok(n) if n > 0 => done += n,
            _ => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sound_carries_on_from_one_piece_to_the_next() {
        let dir = super::super::save::tests::scratch("tape");
        let _ = std::fs::create_dir_all(&dir);
        let origin = Instant::now();
        let mut t = Tape::new(origin);
        t.turn(&dir.join("0"), 0).unwrap();
        // Runs of ten milliseconds whose times are a little off, and a new piece every 700 samples.
        let mut turned = 0;
        for run in 0..20i64 {
            let first = run * 480;
            while (turned + 1) * 700 <= first {
                turned += 1;
                t.turn(&dir.join(turned.to_string()), turned * 700).unwrap();
            }
            let pcm = (first..first + 480).flat_map(|i| [(i + 1) as i16; 2]).collect();
            let when = origin + Duration::from_nanos((first as u64 * 1_000_000_000 / 48_000) + (run as u64 % 3) * 2_000_000);
            t.put(&Chunk { when, pcm });
        }
        drop(t);
        for n in 0..turned {
            let mut got = vec![[0i16; 2]; 700];
            read(&File::open(dir.join(n.to_string())).unwrap(), 0, &mut got);
            assert!(got.iter().enumerate().all(|(i, s)| s[0] as i64 == n * 700 + i as i64 + 1), "piece {n}: {:?}", &got[..3]);
        }
        // Before the beginning and past the end there is silence.
        let mut got = vec![[7i16; 2]; 6];
        read(&File::open(dir.join("0")).unwrap(), -3, &mut got);
        assert_eq!(got.map_first(), [0, 0, 0, 1, 2, 3]);
    }

    trait First {
        fn map_first(&self) -> Vec<i16>;
    }

    impl First for Vec<[i16; 2]> {
        fn map_first(&self) -> Vec<i16> {
            self.iter().map(|s| s[0]).collect()
        }
    }
}
