//! Fortnite: your knocks and eliminations, for auto clips (autoclip.rs).
//!
//! With "Record Replays" on (Fortnite's own setting), the game writes each match to a
//! .replay file: Unreal's chunks, one after the other, with every knock and elimination
//! and its time among them. The file is followed as it grows: only its new end is read,
//! and the big chunks (the match itself) are skipped. The events are encrypted with a key
//! that's written at the start of the same file. Who you are comes from the name of your
//! account's folder; Fortnite's log is never opened (it has login tokens in it).
//! Checked against replays of file version 7 (November 2026).

use crate::autoclip::Moment;
use std::collections::{HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const GAME: &str = "Fortnite";
const MAGIC: u32 = 0x1CA2_E27F;
/// Kills up to this far apart are one clip, and it's saved once no other followed for this long.
const CHAIN_MS: i64 = 15_000;
/// Kills older than this when first seen (Hindsight started mid-match) are only history.
const FRESH_MS: i64 = 30_000;
/// Where the two players start in an elimination.
const PLAYERS_AT: usize = 165;

type Id = [u8; 16];

struct Replay {
    path: PathBuf,
    start_ms: i64,
    /// None: not encrypted
    key: Option<Vec<u8>>,
    live_at: u64,
    /// The first chunk not read yet
    next: u64,
}

pub struct Follower {
    demos: PathBuf,
    me: Vec<Id>,
    replay: Option<Replay>,
    /// Players you knocked who aren't out yet: their elimination is the same kill.
    knocked: HashSet<Id>,
    run: Option<Moment>,
    ready: VecDeque<Moment>,
    /// The replay is finished: so is the match, for you
    pub over: bool,
}

impl Follower {
    /// None: Fortnite has no saved account on this PC.
    pub fn new() -> Option<Self> {
        let saved = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"FortniteGame\Saved");
        let me: Vec<Id> = fs::read_dir(saved.join("Cloud")).ok()?.flatten().filter_map(|e| id_of(&e.file_name().to_string_lossy())).collect();
        (!me.is_empty()).then(|| Self::of(saved.join("Demos"), me))
    }

    fn of(demos: PathBuf, me: Vec<Id>) -> Self {
        Follower { demos, me, replay: None, knocked: HashSet::new(), run: None, ready: VecDeque::new(), over: false }
    }

    /// Take in what the newest replay says since last time.
    pub fn look(&mut self, now_ms: i64) {
        let Some((path, start_ms)) = newest(&self.demos) else { return };
        let Ok(mut f) = File::open(&path) else { return };
        if self.replay.as_ref().is_none_or(|r| r.path != path) {
            let Some(r) = open(&mut f, path, start_ms) else { return };
            self.replay = Some(r);
            self.knocked.clear();
        }
        let Some(r) = &mut self.replay else { return };
        let mut found = Vec::new();
        while let Some(e) = next_event(&mut f, r) {
            found.extend(e);
        }
        self.over = read_u32(&mut f, r.live_at) == Some(0);
        for (at, e) in found {
            self.take(at, e, now_ms);
        }
    }

    fn take(&mut self, at: i64, e: Elim, now_ms: i64) {
        let mine = |p: &Option<Id>| p.is_some_and(|p| self.me.contains(&p));
        let yours = mine(&e.by) && !mine(&e.victim);
        // The one you knocked is out, whoever finished it.
        let had = !e.knock && e.victim.is_some_and(|v| self.knocked.remove(&v));
        if !yours || had {
            return;
        }
        if let (true, Some(v)) = (e.knock, e.victim) {
            self.knocked.insert(v);
        }
        let late = now_ms - at;
        crate::log!("[rewind] Fortnite: a kill was in its replay {:.0} s after it happened", late as f64 / 1000.0);
        if late > FRESH_MS {
            return;
        }
        if self.run.as_ref().is_some_and(|m| at - m.last > CHAIN_MS) {
            self.ready.extend(self.run.take());
        }
        let m = self.run.get_or_insert_with(|| Moment { kills: Vec::new(), last: at, streak: 0, ace: false, champion: String::new() });
        m.kills.push(at);
        m.last = at;
        m.streak += 1;
    }

    /// A moment to save now, if one is over.
    pub fn due(&mut self, now_ms: i64) -> Option<Moment> {
        self.ready.pop_front().or_else(|| self.run.take_if(|m| now_ms - m.last > CHAIN_MS))
    }

    pub fn pending(&self) -> bool {
        self.run.is_some() || !self.ready.is_empty()
    }
}

/// The replay begun last, and when that was.
fn newest(demos: &Path) -> Option<(PathBuf, i64)> {
    fs::read_dir(demos)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("replay")))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.created().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)))
        .max_by_key(|(_, t)| *t)
}

fn id_of(hex: &str) -> Option<Id> {
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut id = [0; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(id)
}

/// Reads through bytes; None past the end.
struct Bytes<'a>(&'a [u8], usize);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.0.get(self.1..self.1.checked_add(n)?)?;
        self.1 += n;
        Some(s)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    /// Unreal's text: its length first, negative for two bytes a letter.
    fn text(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as i32;
        self.take(if n < 0 { n.unsigned_abs() as usize * 2 } else { n as usize })
    }
}

fn read_u32(f: &mut File, at: u64) -> Option<u32> {
    let mut b = [0; 4];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

/// The file's own header. None: not all there yet, or not one this knows.
fn open(f: &mut File, path: PathBuf, start_ms: i64) -> Option<Replay> {
    let mut head = Vec::new();
    f.seek(SeekFrom::Start(0)).ok()?;
    f.take(16 * 1024).read_to_end(&mut head).ok()?;
    let mut b = Bytes(&head, 0);
    if b.u32()? != MAGIC || b.u32()? < 7 {
        return None;
    }
    let versions = b.u32()? as usize;
    b.take(versions.checked_mul(20)?)?;
    b.take(12)?; // length, network version, changelist
    b.text()?;
    let live_at = b.1 as u64;
    b.take(4 + 8 + 4)?; // live, when it began, compressed
    let encrypted = b.u32()? != 0;
    let n = b.u32()? as usize;
    let key = b.take(n)?;
    Some(Replay { path, start_ms, key: encrypted.then(|| key.to_vec()), live_at, next: b.1 as u64 })
}

/// The next whole chunk: Some(None) for one that isn't an elimination, None when there
/// isn't one yet.
#[allow(clippy::option_option)]
fn next_event(f: &mut File, r: &mut Replay) -> Option<Option<(i64, Elim)>> {
    let len = f.metadata().ok()?.len();
    let (kind, size) = (read_u32(f, r.next)?, read_u32(f, r.next + 4)?);
    let end = r.next + 8 + u64::from(size);
    // A size still 0 is one being written.
    if kind > 3 || size == 0 || end > len {
        return None;
    }
    let mut out = None;
    if kind == 3 && size < 64 * 1024 {
        let mut b = vec![0; size as usize];
        f.seek(SeekFrom::Start(r.next + 8)).ok()?;
        f.read_exact(&mut b).ok()?;
        out = event(&b, r.key.as_deref()).map(|(t, e)| (r.start_ms + t, e));
    }
    r.next = end;
    Some(out)
}

/// An elimination and its time in the match (ms); None for the other events.
fn event(chunk: &[u8], key: Option<&[u8]>) -> Option<(i64, Elim)> {
    let mut b = Bytes(chunk, 0);
    b.text()?;
    if b.text()? != b"playerElim\0" {
        return None;
    }
    b.text()?;
    let at = b.u32()?;
    b.u32()?;
    let n = b.u32()? as usize;
    let data = b.take(n)?;
    let e = match key {
        Some(k) => elim(&decrypt(k, data)?),
        None => elim(data),
    }?;
    Some((i64::from(at), e))
}

#[derive(Debug, PartialEq)]
struct Elim {
    /// None: a bot
    victim: Option<Id>,
    by: Option<Id>,
    /// Down, not out
    knock: bool,
}

fn elim(b: &[u8]) -> Option<Elim> {
    fn player(b: &mut Bytes) -> Option<Option<Id>> {
        match b.take(1)?[0] {
            3 => Some(None),
            0x10 => b.text().map(|_| None),
            0x11 => {
                let n = b.take(1)?[0] as usize;
                b.take(n)?.try_into().ok().map(Some)
            }
            _ => None,
        }
    }
    let mut b = Bytes(b, PLAYERS_AT);
    let (victim, by) = (player(&mut b)?, player(&mut b)?);
    b.take(1)?; // the weapon
    match b.u32()? {
        n @ 0..=1 => Some(Elim { victim, by, knock: n == 1 }),
        _ => None,
    }
}

/// AES-256, block by block, by Windows. The padding at the end stays.
#[cfg(windows)]
fn decrypt(key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{BCRYPT_AES_ECB_ALG_HANDLE, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE, BCryptDecrypt, BCryptDestroyKey, BCryptGenerateSymmetricKey};
    let mut out = vec![0; data.len()];
    let mut n = 0;
    unsafe {
        let mut k = BCRYPT_KEY_HANDLE::default();
        BCryptGenerateSymmetricKey(BCRYPT_AES_ECB_ALG_HANDLE, &mut k, None, key, 0).ok().ok()?;
        let done = BCryptDecrypt(k, Some(data), None, None, Some(&mut out), &mut n, BCRYPT_FLAGS(0)).ok();
        let _ = BCryptDestroyKey(k);
        done.ok()?;
    }
    Some(out)
}

#[cfg(not(windows))]
fn decrypt(_key: &[u8], _data: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const ME: Id = [7; 16];
    const A: Id = [1; 16];
    const B: Id = [2; 16];

    fn text(s: &str) -> Vec<u8> {
        [&(s.len() as u32 + 1).to_le_bytes()[..], s.as_bytes(), &[0]].concat()
    }

    fn chunk(kind: u32, body: &[u8]) -> Vec<u8> {
        [&kind.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body].concat()
    }

    fn head() -> Vec<u8> {
        let mut h = [MAGIC, 7, 1].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
        h.extend([0; 20 + 12]);
        h.extend(text("Unsaved Replay"));
        h.extend(1u32.to_le_bytes()); // live
        h.extend([0; 8 + 4 + 4 + 4]); // when, not compressed, not encrypted, no key
        h
    }

    fn hit(at_ms: i64, victim: Option<Id>, by: Id, knock: bool) -> Vec<u8> {
        let mut d = vec![0; PLAYERS_AT];
        match victim {
            Some(v) => d.extend([&[0x11, 16][..], &v].concat()),
            None => d.push(3),
        }
        d.extend([&[0x11, 16][..], &by, &[4], &u32::from(knock).to_le_bytes(), &[0; 4]].concat());
        let t = (at_ms as u32).to_le_bytes();
        chunk(3, &[&text("id")[..], &text("playerElim"), &text("x"), &t, &t, &(d.len() as u32).to_le_bytes(), &d].concat())
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hindsight-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn follows_a_replay_as_it_grows() {
        let d = folder("fortnite");
        let p = d.join("UnsavedReplay-1.replay");
        let mut w = File::create(&p).unwrap();
        let mut add = |b: &[u8]| w.write_all(b).unwrap();
        let mut f = Follower::of(d.clone(), vec![ME]);
        add(&head()[..30]);
        f.look(0);
        assert!(f.replay.is_none(), "half a header");
        add(&head()[30..]);
        let start = newest(&d).unwrap().1;
        add(&chunk(1, &[9; 5000]));
        // Long ago: only history.
        add(&hit(10_000, Some(A), ME, true));
        f.look(start + 100_000);
        assert!(!f.pending() && !f.over);
        // The one knocked back then is out: not a new kill. A knock and its elimination are one.
        add(&hit(100_000, Some(A), ME, false));
        add(&hit(101_000, Some(B), ME, true));
        add(&hit(103_000, Some(B), ME, false));
        add(&hit(104_000, Some(ME), A, true));
        let bot = hit(112_000, None, ME, false);
        add(&bot[..60]);
        f.look(start + 105_000);
        assert!(f.due(start + 112_000).is_none(), "another may follow");
        add(&bot[60..]);
        f.look(start + 113_000);
        let m = f.due(start + 128_000).unwrap();
        assert_eq!((m.kills.as_slice(), m.streak), (&[start + 101_000, start + 112_000][..], 2));
        assert_eq!(crate::cs2_live::title(&m), "2 kills");
        // Two fights seen at once are two clips; doing it to yourself is none.
        add(&hit(200_000, Some(A), ME, false));
        add(&hit(220_000, Some(B), ME, false));
        add(&hit(221_000, Some(ME), ME, false));
        f.look(start + 222_000);
        assert_eq!(f.due(start + 222_000).unwrap().last, start + 200_000);
        assert!(f.due(start + 222_000).is_none() && f.pending());
        assert_eq!(f.due(i64::MAX).unwrap().last, start + 220_000);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn decrypts_like_the_standard_says() {
        // FIPS 197, appendix C.3
        let key: Vec<u8> = (0..32).collect();
        let plain: Vec<u8> = (0..16).map(|i| i * 0x11).collect();
        assert_eq!(decrypt(&key, &id_of("8ea2b7ca516745bfeafc49904b496089").unwrap()).unwrap(), plain);
    }

    /// Plays this PC's own replays back as if they were being written (ignored: needs
    /// Fortnite's replays here). Prints no names.
    #[test]
    #[ignore]
    fn live_follow() {
        let real = Follower::new().expect("Fortnite was played here");
        let (mut all, mut slowest) = (0, 0);
        for e in fs::read_dir(&real.demos).unwrap().flatten() {
            let bytes = fs::read(e.path()).unwrap();
            let d = folder("fortnite-real");
            let mut w = File::create(d.join("a.replay")).unwrap();
            let start = newest(&d).unwrap().1;
            let mut f = Follower::of(d.clone(), real.me.clone());
            let r = open(&mut File::open(e.path()).unwrap(), e.path(), 0).unwrap();
            w.write_all(&bytes[..r.next as usize]).unwrap();
            let (mut at, mut now, mut got) = (r.next as usize, start, Vec::new());
            while at < bytes.len() {
                let mut b = Bytes(&bytes, at);
                let (kind, size) = (b.u32().unwrap(), b.u32().unwrap() as usize);
                let body = b.take(size).unwrap();
                if kind == 1 {
                    now = start + i64::from(u32::from_le_bytes(body[4..8].try_into().unwrap()));
                } else if let Some((t, _)) = (kind == 3).then(|| event(body, r.key.as_deref())).flatten() {
                    now = now.max(start + t);
                }
                w.write_all(&bytes[at..b.1]).unwrap();
                at = b.1;
                let t = std::time::Instant::now();
                f.look(now);
                slowest = slowest.max(t.elapsed().as_micros());
                got.extend(f.due(now));
            }
            got.extend(std::iter::from_fn(|| f.due(i64::MAX)));
            assert!(f.over, "the replay is finished");
            for m in &got {
                println!("{} | at {:?} s", crate::cs2_live::title(m), m.kills.iter().map(|k| (k - start) / 1000).collect::<Vec<_>>());
            }
            println!("-- {} clips", got.len());
            all += got.len();
            let _ = fs::remove_dir_all(&d);
        }
        println!("slowest look {slowest} µs");
        assert!(all > 0);
    }
}
