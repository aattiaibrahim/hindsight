//! Auto clips and finished matches (for Stats) in Teamfight Tactics (its own client, not the one inside League).
//!
//! TFT has no live data to ask for, but it writes two files while you play: its log (your
//! fights starting and being won, your units reaching 3 stars) and the match's standings
//! (everyone's health, about once a round). `Watcher` turns those into moments: a win, a
//! 3-star unit, and a knockout in a fight you won once few players are left. TFT doesn't
//! say who knocked someone out. Nothing looks at the screen or reads the game's memory.

use crate::stats::Row;
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

pub const GAME: &str = "Teamfight Tactics";

/// A moment is over this long after the last thing in it.
const WAIT_MS: i64 = 11_000;
/// Knockouts count once this many players or fewer are left.
const FEW_LEFT: usize = 3;
/// How far back a fight goes when its start wasn't seen (Hindsight started during it).
const FIGHT_MS: i64 = 30_000;
/// The most of the log read at once. Your name is in its first 2 MB or so.
const CHUNK: u64 = 4 << 20;

/// One clip's worth. Times are the wall clock's (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub from: i64,
    last: i64,
    won: bool,
    stars: Vec<String>,
    /// Players left after a knockout
    left: Option<usize>,
}

impl Moment {
    /// "1st place", "3-star Kennen", "Knockout, 2 left"
    pub fn title(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.won {
            parts.push("1st place".into());
        }
        parts.extend(self.stars.iter().map(|s| format!("3-star {s}")));
        if let (false, Some(n)) = (self.won, self.left) {
            parts.push(format!("Knockout, {n} left"));
        }
        parts.join(" and ")
    }
}

#[derive(Default)]
struct Watcher {
    /// "name#tag", lower case
    me: String,
    game: u64,
    /// Others knocked out so far
    out: usize,
    me_out: bool,
    /// The match is decided for you: won, or knocked out.
    over: bool,
    /// When the current fight started, and when you won it
    fight: Option<i64>,
    won_at: Option<i64>,
    /// A knockout this fight, with this many left, not yet known to be in a fight you won
    knocked: Option<usize>,
    run: Option<Moment>,
}

/// The unit in a line of the log
fn unit(line: &str) -> Option<String> {
    unit_name(line[line.find("{DA_")? + 1..].split_once('}')?.0)
}

/// "DA_RenataGlasc19" → "Renata Glasc"
fn unit_name(id: &str) -> Option<String> {
    let id = id.strip_prefix("DA_")?.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut out = String::new();
    for c in id.chars() {
        if c.is_uppercase() && out.ends_with(char::is_lowercase) {
            out.push(' ');
        }
        out.push(c);
    }
    (!out.is_empty()).then_some(out)
}

fn is_me(p: &Value, me: &str) -> bool {
    let t = |k: &str| p[k].as_str().unwrap_or("").to_lowercase();
    !me.is_empty() && format!("{}#{}", t("riotIdGameName"), t("riotIdTagLine")) == me
}

fn is_out(p: &Value) -> bool {
    p["health"].as_i64().is_some_and(|h| h <= 0) && p["ffaStanding"].as_i64().unwrap_or(0) > 0
}

/// Before the match starts everyone's health is -1.
fn started(players: &[Value]) -> bool {
    players.iter().any(|p| p["health"].as_i64().unwrap_or(-1) != -1)
}

/// Your match in the standings, once it's decided for you. `ended`: when they were written.
/// Double Up isn't counted: whether its places are yours or your pair's isn't known.
fn result(v: &Value, me: &str, ended: i64) -> Option<Row> {
    let (game, players) = (v["gameId"].as_u64()?, v["statsBlock"]["players"].as_array()?);
    let you = players.iter().find(|p| is_me(p, me))?;
    let length = v["statsBlock"]["gameLengthSeconds"].as_i64().filter(|s| *s > 0)?;
    let place = you["ffaStanding"].as_u64().filter(|p| (1..=8).contains(p))? as u32;
    let won = players.iter().all(|p| is_me(p, me) || is_out(p));
    if !started(players) || you["partnerGroupId"].as_i64().unwrap_or(0) != 0 || !(is_out(you) || won) {
        return None;
    }
    // Your strongest units first.
    let mut board: Vec<&Value> = you["boardPieces"].as_array().map(|b| b.iter().collect()).unwrap_or_default();
    board.sort_by_key(|u| std::cmp::Reverse((u["starLevel"].as_u64(), u["price"].as_u64())));
    let mut agents: Vec<String> = Vec::new();
    for u in board.iter().filter_map(|u| unit_name(u["championName"].as_str()?)) {
        if !agents.contains(&u) {
            agents.push(u);
        }
    }
    Some(Row {
        id: game.to_string(),
        started_ms: ended - length * 1000,
        ended_ms: ended,
        mode: match v["queueType"].as_str() {
            Some("RANKED_TFT") => "Ranked",
            Some("NORMAL_TFT") => "Normal",
            _ => "",
        }
        .into(),
        agent: agents.first().cloned().unwrap_or_default(),
        agents,
        place: Some(place),
        won: Some(u32::from(place <= 4)),
        lost: Some(u32::from(place > 4)),
        ..Default::default()
    })
}

impl Watcher {
    fn add(&mut self, from: i64, now: i64) -> &mut Moment {
        let run = self.run.get_or_insert(Moment { from, last: now, won: false, stars: Vec::new(), left: None });
        run.from = run.from.min(from);
        run.last = now;
        run
    }

    fn fight_start(&self, now: i64) -> i64 {
        self.fight.unwrap_or(now - FIGHT_MS)
    }

    /// One line of TFT's log, read at `now`.
    fn line(&mut self, l: &str, now: i64) {
        if let Some((_, name)) = l.split_once("Received an updated game name/tag line: ") {
            self.me = name.trim().to_lowercase();
        } else if l.contains("ETFTPhaseType::PlanningDeparture") {
            // Said more than once, all at the same time.
            if self.fight.is_none_or(|f| now - f > 5_000) {
                (self.fight, self.won_at, self.knocked) = (Some(now), None, None);
            }
        } else if l.contains("VO.Army.Round.UnitCombatVictory") {
            self.won_at = Some(now);
            self.knockout(now);
        } else if l.contains("VO.Unit.StarUp.3Star")
            && !self.me_out
            && let Some(u) = unit(l)
        {
            let run = self.add(now, now);
            if !run.stars.contains(&u) {
                run.stars.push(u);
            }
        }
    }

    /// The standings may say it a moment before the log says you won, or the other way round.
    fn knockout(&mut self, now: i64) {
        if self.won_at.is_some()
            && let Some(left) = self.knocked.take()
        {
            let from = self.fight_start(now);
            self.add(from, now).left = Some(left);
        }
    }

    /// The match's standings, just rewritten.
    fn standings(&mut self, v: &Value, now: i64) {
        let (Some(game), Some(players)) = (v["gameId"].as_u64(), v["statsBlock"]["players"].as_array()) else { return };
        let on = started(players);
        let is_out = |p: &Value| on && is_out(p);
        let me = players.iter().find(|p| is_me(p, &self.me));
        // In Double Up your partner wins with you.
        let pair = me.and_then(|m| m["partnerGroupId"].as_i64()).unwrap_or(0);
        let others: Vec<&Value> = players.iter().filter(|p| !me.is_some_and(|m| std::ptr::eq(m, *p)) && (pair == 0 || p["partnerGroupId"].as_i64() != Some(pair))).collect();
        let out = others.iter().filter(|p| is_out(p)).count();
        self.me_out = me.is_some_and(is_out);
        if game != self.game {
            // Another match, or the first look at this one: who's out already is history.
            (self.game, self.out, self.over, self.knocked) = (game, out, self.me_out || out == others.len(), None);
            return;
        }
        let more = out > self.out;
        self.out = out;
        self.over |= self.me_out;
        if !more || self.me_out || me.is_none() {
            return;
        }
        if out == others.len() {
            self.over = true;
            let from = self.fight_start(now);
            self.add(from, now).won = true;
        } else if players.iter().filter(|p| !is_out(p)).count() <= FEW_LEFT {
            self.knocked = Some(players.iter().filter(|p| !is_out(p)).count());
            self.knockout(now);
        }
    }

    fn due(&mut self, now: i64) -> Option<Moment> {
        self.run.take_if(|r| now - r.last >= WAIT_MS)
    }
}

/// Reads what's new in TFT's two files.
pub struct Follower {
    dir: PathBuf,
    w: Watcher,
    /// How far the log is read; None before the first look
    at: Option<u64>,
    /// A line only half written so far
    rest: Vec<u8>,
    /// When the standings last looked at were written, and whether your name was known
    stats: Option<(SystemTime, bool)>,
    ended: Option<Row>,
}

impl Follower {
    pub fn new() -> Option<Follower> {
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("TFT/Saved/Logs");
        Some(Follower { dir, w: Watcher::default(), at: None, rest: Vec::new(), stats: None, ended: None })
    }

    pub fn look(&mut self, now: i64) {
        let _ = self.read_log(now);
        let file = self.dir.join("TFTEoGStats.json");
        let Ok(changed) = fs::metadata(&file).and_then(|m| m.modified()) else { return };
        let seen = Some((changed, !self.w.me.is_empty()));
        // Caught half written: read again at the next look.
        if self.stats != seen
            && let Some(v) = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            self.stats = seen;
            self.w.standings(&v, now);
            let written = changed.duration_since(SystemTime::UNIX_EPOCH).map_or(now, |d| d.as_millis() as i64);
            self.ended = result(&v, &self.w.me, written).or(self.ended.take());
        }
    }

    fn read_log(&mut self, now: i64) -> std::io::Result<()> {
        let mut f = fs::File::open(self.dir.join("TFT.log"))?;
        let len = f.metadata()?.len();
        let first = self.at.is_none();
        // Shorter than before: TFT was started again.
        let at = self.at.filter(|a| *a <= len).unwrap_or_else(|| {
            self.rest.clear();
            0
        });
        if at == len {
            return Ok(());
        }
        f.seek(SeekFrom::Start(at))?;
        let mut new = Vec::new();
        let n = f.take(CHUNK).read_to_end(&mut new)? as u64;
        self.rest.extend(new);
        let done = self.rest.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let lines: Vec<u8> = self.rest.drain(..done).collect();
        for l in String::from_utf8_lossy(&lines).lines() {
            // At the first look only your name matters: the rest has already happened.
            if !first || l.contains("game name/tag line") {
                self.w.line(l, now);
            }
        }
        self.at = Some(at + n);
        if first && len > at + n {
            self.rest.clear();
            self.at = Some(len);
        }
        Ok(())
    }

    pub fn pending(&self) -> bool {
        self.w.run.is_some()
    }

    /// The match that just ended for you, handed out once (and TFT's last one, when it opens).
    pub fn ended(&mut self) -> Option<Row> {
        self.ended.take()
    }

    pub fn over(&self) -> bool {
        self.w.over
    }

    pub fn due(&mut self, now: i64) -> Option<Moment> {
        self.w.due(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIGHT: &str = "TFT: [Client] Phase[ETFTPhaseType::PlanningDeparture]";
    const WON: &str = "TFT: [Client] TFTAudioEventSubsystem: Trigger[Audio.Event.VO.Army.Round.UnitCombatVictory] Actor[TFTCharacter_2147282208 {DA_Ekko19}]";

    fn watcher() -> Watcher {
        let mut w = Watcher::default();
        w.line("RGIOPIdentity: Received an updated game name/tag line: Me#NA1", 0);
        w.standings(&table(&[-1; 8]), 0);
        w
    }

    /// Everyone's health, yours first.
    fn table(health: &[i64]) -> Value {
        let players: Vec<Value> = health.iter().enumerate().map(|(i, h)| json!({"riotIdGameName": if i == 0 { "Me".into() } else { format!("P{i}") }, "riotIdTagLine": "NA1", "health": h, "ffaStanding": i + 1, "partnerGroupId": 0})).collect();
        json!({"gameId": 7, "statsBlock": {"players": players}})
    }

    #[test]
    fn three_stars_are_named() {
        let mut w = watcher();
        w.line("Trigger[Audio.Event.VO.Unit.StarUp.2Star] Actor[A {DA_Jax19}]", 1_000);
        assert_eq!(w.run, None);
        w.line("Actor[A {DA_RenataGlasc19}] and Event[Audio.Event.VO.Unit.StarUp.3Star] was blocked by InterruptChannel[X]", 2_000);
        assert_eq!(w.due(12_000), None);
        let m = w.due(13_000).unwrap();
        assert_eq!((m.title().as_str(), m.from), ("3-star Renata Glasc", 2_000));
        assert_eq!(w.due(99_000), None);
    }

    #[test]
    fn knockouts_need_a_won_fight_and_few_players() {
        let mut w = watcher();
        // Won, but 4 are left.
        w.line(FIGHT, 100_000);
        w.line(WON, 120_000);
        w.standings(&table(&[50, 9, 9, 9, 0, 0, -3, -5]), 121_000);
        assert_eq!(w.run, None);
        // Down to 3, but you lost: the last fight's win doesn't count.
        w.line(FIGHT, 200_000);
        w.standings(&table(&[40, 9, 9, -1, 0, 0, -3, -5]), 221_000);
        w.line(FIGHT, 300_000);
        w.line(WON, 320_000);
        assert_eq!(w.run, None);
        // Down to 2, and the standings came just before the log said you won.
        w.line(FIGHT, 400_000);
        w.standings(&table(&[40, 9, -2, -1, 0, 0, -3, -5]), 420_000);
        assert_eq!(w.run, None);
        w.line(WON, 422_000);
        let m = w.due(433_000).unwrap();
        assert_eq!((m.title().as_str(), m.from), ("Knockout, 2 left", 400_000));
        assert!(!w.over);
        // The last one: one clip, for the win.
        w.line(FIGHT, 500_000);
        w.line(WON, 520_000);
        w.standings(&table(&[40, -9, -2, -1, 0, 0, -3, -5]), 521_000);
        assert!(w.over);
        assert_eq!(w.due(532_000).unwrap().title(), "1st place");
        // Written again as the match closes: nothing new.
        w.standings(&table(&[40, -9, -2, -1, 0, 0, -3, -5]), 540_000);
        assert_eq!(w.run, None);
    }

    #[test]
    fn nothing_after_youre_out_or_from_before() {
        let mut w = watcher();
        w.standings(&table(&[-4, 9, 9, 9, 0, 0, -3, -5]), 1_000);
        assert!(w.over);
        w.line(WON, 2_000);
        w.standings(&table(&[-4, 9, 9, 0, 0, 0, -3, -5]), 3_000);
        w.standings(&table(&[-4, 9, 0, 0, 0, 0, -3, -5]), 4_000);
        w.line("Trigger[Audio.Event.VO.Unit.StarUp.3Star] Actor[A {DA_Jax19}]", 5_000);
        assert_eq!(w.run, None);
        // Yesterday's finished match, still in the file when Hindsight starts.
        let mut w = Watcher { me: "me#na1".into(), ..Default::default() };
        w.standings(&table(&[40, -9, -2, -1, 0, 0, -3, -5]), 1_000);
        assert_eq!(w.run, None);
    }

    #[test]
    fn a_match_counts_once_its_decided_for_you() {
        let v = |health: &[i64]| {
            let mut v = table(health);
            v["queueType"] = json!("RANKED_TFT");
            v["statsBlock"]["gameLengthSeconds"] = json!(2000);
            v["statsBlock"]["players"][0]["ffaStanding"] = json!(5);
            v["statsBlock"]["players"][0]["boardPieces"] = json!([{"championName": "DA_Alune19", "starLevel": 2, "price": 4}, {"championName": "DA_DrMundo19", "starLevel": 2, "price": 5}, {"championName": "DA_Alune19", "starLevel": 1, "price": 4}]);
            v
        };
        assert_eq!(result(&v(&[-1; 8]), "me#na1", 9_000_000), None, "not started");
        assert_eq!(result(&v(&[20, 9, 9, 9, 9, 0, -3, -5]), "me#na1", 9_000_000), None, "still playing");
        let out = v(&[-2, 9, 9, 9, 9, 0, -3, -5]);
        let r = result(&out, "me#na1", 9_000_000).unwrap();
        assert_eq!((r.place, r.won, r.mode.as_str(), r.started_ms), (Some(5), Some(0), "Ranked", 7_000_000));
        assert_eq!(r.agents, ["Dr Mundo", "Alune"]);
        assert_eq!(result(&out, "", 9_000_000), None, "your name isn't known yet");
        let mut won = v(&[35, 0, 0, 0, 0, 0, -3, -5]);
        won["statsBlock"]["players"][0]["ffaStanding"] = json!(1);
        assert_eq!(result(&won, "me#na1", 0).map(|r| (r.place, r.won)), Some((Some(1), Some(1))));
        won["statsBlock"]["players"][0]["partnerGroupId"] = json!(2);
        assert_eq!(result(&won, "me#na1", 0), None, "Double Up");
    }

    /// This PC's last match: cargo test --lib tft_live::tests::live_last -- --ignored --nocapture --exact
    #[test]
    #[ignore]
    fn live_last() {
        let mut f = Follower::new().unwrap();
        f.look(0);
        println!("{:?}", f.ended());
    }

    #[test]
    fn reads_only_whats_new_in_the_log() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("hindsight-tft-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("TFT.log");
        let star = "Trigger[Audio.Event.VO.Unit.StarUp.3Star] Actor[A {DA_Jax19}]\r\n";
        fs::write(&log, format!("X: Received an updated game name/tag line: Me#NA1\r\n{star}")).unwrap();
        let mut f = Follower { dir: dir.clone(), w: Watcher::default(), at: None, rest: Vec::new(), stats: None, ended: None };
        let mut over = table(&[40, -9, -2, -1, 0, 0, -3, -5]);
        over["statsBlock"]["gameLengthSeconds"] = json!(1500);
        fs::write(dir.join("TFTEoGStats.json"), over.to_string()).unwrap();
        f.look(0);
        assert_eq!(f.ended().and_then(|r| r.place), Some(1), "the last match, still in the file");
        f.look(0);
        assert_eq!(f.ended(), None);
        assert_eq!((f.w.me.as_str(), f.pending()), ("me#na1", false));
        let mut a = fs::OpenOptions::new().append(true).open(&log).unwrap();
        a.write_all(&star.as_bytes()[..30]).unwrap();
        f.look(1_000);
        assert!(!f.pending());
        a.write_all(&star.as_bytes()[30..]).unwrap();
        f.look(2_000);
        assert_eq!(f.due(13_000).unwrap().title(), "3-star Jax");
        // Started again: a new, shorter log is read from its start.
        fs::write(&log, star).unwrap();
        f.look(20_000);
        assert!(f.pending());
        fs::remove_dir_all(&dir).unwrap();
    }
}
