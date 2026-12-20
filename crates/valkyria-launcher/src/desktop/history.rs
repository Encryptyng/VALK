//! Local play history. Each launch owns one record, even with multiple launcher windows.
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Serialize, Deserialize)]
struct Record {
    start: i64,
    seconds: u64,
}
#[derive(Default, Clone)]
pub struct Summary {
    pub daily: BTreeMap<Date, u64>,
    pub sessions: u64,
    pub total: u64,
    pub longest: u64,
}
impl Summary {
    fn add(&mut self, record: &Record, zone: &TimeZone) {
        let mut left = record.seconds;
        if left == 0 {
            return;
        }
        let mut at = record.start;
        self.sessions += 1;
        self.total += left;
        self.longest = self.longest.max(left);
        while left > 0 {
            let Ok(timestamp) = Timestamp::from_second(at) else { break };
            let local = timestamp.to_zoned_datetime(zone.clone());
            let next = local
                .tomorrow()
                .and_then(|d| d.start_of_day())
                .map(|d| d.timestamp().as_second())
                .unwrap_or(i64::MAX);
            let take = left.min(next.saturating_sub(at).max(1) as u64);
            *self.daily.entry(local.date()).or_default() += take;
            left -= take;
            at += take as i64;
        }
    }
    pub fn streaks(&self, today: Date) -> (usize, usize) {
        let mut previous = None;
        let (mut current, mut best) = (0, 0);
        for &date in self.daily.keys() {
            if date > today {
                break;
            }
            current = if previous == date.yesterday().ok() { current + 1 } else { 1 };
            best = best.max(current);
            previous = Some(date);
        }
        if previous != Some(today) && previous != today.yesterday().ok() {
            current = 0;
        }
        (current, best)
    }
}
struct Active {
    start: i64,
    clock: Instant,
    path: PathBuf,
    saved: u64,
}
impl Active {
    fn record(&self) -> Record {
        Record {
            start: self.start,
            seconds: self.clock.elapsed().as_secs(),
        }
    }
    fn save(&mut self, force: bool) -> io::Result<()> {
        let record = self.record();
        if !force && record.seconds < self.saved + 30 {
            return Ok(());
        }
        self.saved = record.seconds;
        if record.seconds == 0 {
            return Ok(());
        }
        let tmp = self.path.with_extension("tmp");
        fs::create_dir_all(self.path.parent().unwrap())?;
        fs::write(&tmp, serde_json::to_vec(&record)?)?;
        fs::rename(tmp, &self.path)
    }
}
pub struct History {
    zone: TimeZone,
    completed: Summary,
    active: Option<Active>,
}
impl History {
    pub fn new(root: &Path, preview: bool) -> (Self, usize) {
        let mut history = Self {
            zone: TimeZone::system(),
            completed: Summary::default(),
            active: None,
        };
        let mut skipped = 0;
        if !preview {
            let dir = root.join(".local/playtime");
            match fs::read_dir(dir) {
                Ok(entries) => {
                    for item in entries {
                        let Ok(item) = item else {
                            skipped += 1;
                            continue;
                        };
                        let path = item.path();
                        if !path.extension().is_some_and(|s| s == "json") {
                            continue;
                        }
                        let record = fs::read(path)
                            .ok()
                            .and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
                        if let Some(record) = record
                            .filter(|r| r.seconds <= 366 * 86400 && r.start > 0 && r.start <= Timestamp::now().as_second())
                        {
                            history.completed.add(&record, &history.zone);
                        } else {
                            skipped += 1;
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => skipped += 1,
            }
        }
        (history, skipped)
    }
    pub fn start(&mut self, root: &Path, pid: u32) {
        let now = Timestamp::now();
        let path = root
            .join(".local/playtime")
            .join(format!("{}-{pid}.json", now.as_millisecond()));
        self.active = Some(Active {
            start: now.as_second(),
            clock: Instant::now(),
            path,
            saved: 0,
        });
    }
    pub fn elapsed_secs(&self) -> u64 {
        self.active.as_ref().map_or(0, |a| a.clock.elapsed().as_secs())
    }
    pub fn tick(&mut self, finished: bool) -> io::Result<()> {
        if finished {
            if let Some(mut a) = self.active.take() {
                self.completed.add(&a.record(), &self.zone);
                return a.save(true);
            }
        } else if let Some(a) = self.active.as_mut() {
            return a.save(false);
        }
        Ok(())
    }
    pub fn snapshot(&self) -> (Date, Summary) {
        let today = Timestamp::now().to_zoned_datetime(self.zone.clone()).date();
        let mut summary = self.completed.clone();
        if let Some(a) = &self.active {
            summary.add(&a.record(), &self.zone);
        }
        (today, summary)
    }
}
impl Drop for History {
    fn drop(&mut self) {
        let _ = self.tick(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_midnight_and_short_dst_day() {
        let mut data = Summary::default();
        let zone = TimeZone::get("Europe/Budapest").unwrap();
        let start = "2026-03-28T22:30:00Z".parse::<Timestamp>().unwrap().as_second();
        data.add(&Record { start, seconds: 86400 }, &zone);
        assert_eq!(data.daily.values().copied().collect::<Vec<_>>(), [1800, 23 * 3600, 1800]);
        assert_eq!(data.sessions, 1);
        assert_eq!(data.streaks("2026-03-31".parse().unwrap()), (3, 3));
        assert_eq!(data.streaks("2026-04-01".parse().unwrap()), (0, 3));
    }
    #[test]
    fn checkpoint_and_exit_do_not_double_count() {
        let root = std::env::temp_dir().join(format!("playtime-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let (mut history, _) = History::new(&root, false);
        history.start(&root, 12);
        let active = history.active.as_mut().unwrap();
        let path = active.path.clone();
        active.clock -= std::time::Duration::from_secs(64);
        history.tick(false).unwrap();
        assert_eq!(history.snapshot().1.sessions, 1);
        history.tick(true).unwrap();
        let (loaded, errors) = History::new(&root, false);
        assert_eq!(errors, 0);
        let data = loaded.snapshot().1;
        assert_eq!(data.sessions, 1);
        assert!(data.total >= 64);
        assert_eq!(data.daily.values().sum::<u64>(), data.total);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root.join(".local/playtime")).unwrap();
        fs::remove_dir(root.join(".local")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
