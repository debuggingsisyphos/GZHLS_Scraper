use std::{
    fs,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use wreq::StatusCode;
use wreq_util::Emulation;

const MAX_ATTEMPTS: u32 = 3;
const BLOCKED_BACKOFF_STEP: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const BLOCKING_STATUSES: [StatusCode; 3] = [
    StatusCode::FORBIDDEN,
    StatusCode::TOO_MANY_REQUESTS,
    StatusCode::SERVICE_UNAVAILABLE,
];

pub struct FetchedPage {
    /// Where the request ended up after redirects.
    pub final_url: String,
    pub html: String,
}

/// Keeps every fetched page on disk, numbered in fetch order, to debug the parsers offline.
pub struct PageArchive {
    directory: PathBuf,
    saved_pages: usize,
}

impl PageArchive {
    pub fn create(directory: PathBuf) -> Result<Self> {
        fs::create_dir_all(&directory)
            .with_context(|| format!("can't create {}", directory.display()))?;
        Ok(Self {
            directory,
            saved_pages: 0,
        })
    }

    fn save(&mut self, html: &str) {
        self.saved_pages += 1;
        let path = self.directory.join(format!("{:04}.html", self.saved_pages));
        if let Err(error) = fs::write(&path, html) {
            eprintln!("  can't save {}: {error}", path.display());
        }
    }
}

/// An HTTP client that looks like Chrome, waits between requests and backs off when blocked.
pub struct PoliteClient {
    http: wreq::Client,
    delay_between_requests: Duration,
    page_archive: Option<PageArchive>,
}

impl PoliteClient {
    pub fn new(
        delay_between_requests: Duration,
        page_archive: Option<PageArchive>,
    ) -> Result<Self> {
        let http = wreq::Client::builder()
            .emulation(Emulation::Chrome149)
            .cookie_store(true)
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        Ok(Self {
            http,
            delay_between_requests,
            page_archive,
        })
    }

    pub async fn fetch(&mut self, url: &str) -> Result<FetchedPage> {
        for attempt in 1..=MAX_ATTEMPTS {
            tokio::time::sleep(self.delay_between_requests + random_jitter()).await;

            let response = self.http.get(url).send().await.context("request failed")?;
            let status = response.status();
            let final_url = response.uri().to_string();
            let html = response.text().await.context("can't read response")?;

            if let Some(archive) = &mut self.page_archive {
                archive.save(&html);
            }

            if looks_blocked(status, &html) {
                let backoff = BLOCKED_BACKOFF_STEP * attempt;
                eprintln!(
                    "  blocked or rate-limited (HTTP {status}), waiting {}s...",
                    backoff.as_secs()
                );
                tokio::time::sleep(backoff).await;
                continue;
            }
            if !status.is_success() {
                bail!("HTTP {status}");
            }
            return Ok(FetchedPage { final_url, html });
        }
        bail!("blocked")
    }
}

fn looks_blocked(status: StatusCode, html: &str) -> bool {
    BLOCKING_STATUSES.contains(&status)
        || html.contains("cf-chl")
        || html.to_lowercase().contains("captcha")
}

/// Between 0 and 1 second, so requests don't arrive in a machine-like rhythm.
fn random_jitter() -> Duration {
    let random_bits = RandomState::new().hash_one(());
    Duration::from_secs_f64((random_bits >> 11) as f64 / (1u64 << 53) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_stays_below_one_second() {
        assert!(
            (0..100)
                .map(|_| random_jitter())
                .all(|jitter| jitter < Duration::from_secs(1))
        );
    }

    #[test]
    fn detects_blocking() {
        assert!(looks_blocked(StatusCode::TOO_MANY_REQUESTS, ""));
        assert!(looks_blocked(
            StatusCode::OK,
            "<p>Please solve the CAPTCHA</p>"
        ));
        assert!(!looks_blocked(StatusCode::OK, "<h1>Samsung 990 Pro</h1>"));
    }
}
