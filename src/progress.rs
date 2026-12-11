use std::time::{Duration, Instant};

/// Counts products as they are started and estimates the time left.
pub struct Progress {
    total: usize,
    started: usize,
    since: Instant,
}

impl Progress {
    pub fn new(total: usize) -> Self {
        Self {
            total,
            started: 0,
            since: Instant::now(),
        }
    }

    /// Marks the next product as started, e.g. `[1243/5000] 24%, about 2h 05m left`.
    pub fn next(&mut self) -> String {
        let finished = self.started as u32;
        self.started += 1;
        let percent = finished as usize * 100 / self.total.max(1);
        let mut line = format!("[{}/{}] {percent}%", self.started, self.total);
        if finished > 0 {
            let left = (self.total - finished as usize) as u32;
            let time_left = self.since.elapsed() / finished * left;
            line += &format!(", about {} left", human(time_left));
        }
        line
    }
}

fn human(duration: Duration) -> String {
    let minutes = duration.as_secs().div_ceil(60);
    match minutes {
        0..=1 => "1m".into(),
        2..=59 => format!("{minutes}m"),
        _ => format!("{}h {:02}m", minutes / 60, minutes % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_durations() {
        assert_eq!(human(Duration::from_secs(20)), "1m");
        assert_eq!(human(Duration::from_secs(12 * 60)), "12m");
        assert_eq!(human(Duration::from_secs(2 * 3600 + 5 * 60)), "2h 05m");
    }
}
