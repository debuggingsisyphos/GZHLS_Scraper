use std::{
    fs,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use wreq::header::{ACCEPT_LANGUAGE, HeaderMap, HeaderValue};
use wreq_util::Emulation;

const MAX_ATTEMPTS: u32 = 3;

pub struct Page {
    /// Where the request ended up after redirects.
    pub final_url: String,
    pub html: String,
}

/// Looks like Chrome, waits between requests and backs off when blocked.
pub struct PoliteClient {
    http: wreq::Client,
    delay: Duration,
    /// Every fetched page is saved here, to debug the parser offline.
    debug_dir: Option<PathBuf>,
    pages_fetched: usize,
}

impl PoliteClient {
    pub fn new(delay: Duration, debug_dir: Option<PathBuf>) -> Result<Self> {
        if let Some(dir) = &debug_dir {
            fs::create_dir_all(dir).with_context(|| format!("can't create {}", dir.display()))?;
        }
        let german_browser = HeaderMap::from_iter([(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7"),
        )]);
        let http = wreq::Client::builder()
            .emulation(Emulation::Chrome149)
            .default_headers(german_browser)
            .cookie_store(true)
            .redirect(wreq::redirect::Policy::limited(10))
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            http,
            delay,
            debug_dir,
            pages_fetched: 0,
        })
    }

    pub async fn fetch(&mut self, url: &str) -> Result<Page> {
        for attempt in 1..=MAX_ATTEMPTS {
            tokio::time::sleep(self.delay + random_jitter()).await;

            let response = self.http.get(url).send().await.context("request failed")?;
            let status = response.status();
            let final_url = response.uri().to_string();
            let html = response.text().await.context("can't read response")?;
            self.save_for_debugging(&html);

            // A challenge needs a real browser; retrying only makes the block last longer.
            if html.contains("_cf_chl_opt") || html.to_lowercase().contains("captcha") {
                bail!("Geizhals asks for a browser check (Cloudflare challenge) on {url}");
            }
            let rate_limited = matches!(status.as_u16(), 403 | 429 | 503);
            if rate_limited {
                let wait = Duration::from_secs(30) * attempt;
                eprintln!(
                    "  blocked or rate-limited (HTTP {status}), waiting {}s...",
                    wait.as_secs()
                );
                tokio::time::sleep(wait).await;
                continue;
            }
            if !status.is_success() {
                bail!("HTTP {status}");
            }
            return Ok(Page { final_url, html });
        }
        bail!("blocked")
    }

    fn save_for_debugging(&mut self, html: &str) {
        self.pages_fetched += 1;
        if let Some(dir) = &self.debug_dir {
            let path = dir.join(format!("{:04}.html", self.pages_fetched));
            if let Err(error) = fs::write(&path, html) {
                eprintln!("  can't save {}: {error}", path.display());
            }
        }
    }
}

/// Up to one second, so requests don't arrive in a machine-like rhythm.
fn random_jitter() -> Duration {
    Duration::from_millis(RandomState::new().hash_one(()) % 1000)
}
