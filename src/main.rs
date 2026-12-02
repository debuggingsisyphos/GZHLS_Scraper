mod parse;

use std::{fs, path::PathBuf, time::Duration};

use anyhow::{bail, Context, Result};
use clap::Parser;
use rand::Rng;
use serde::Serialize;
use wreq_util::Emulation;

/// Look up hardware prices on Geizhals: CSV of products in, CSV of shop offers out.
///
/// The input CSV needs a header row with a `query` column (product name, EAN or
/// manufacturer part number) and/or a `url` column (a Geizhals product page,
/// which skips the search step and avoids mismatches).
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Input CSV file
    input: PathBuf,

    /// Output CSV file
    #[arg(short, long, default_value = "prices.csv")]
    output: PathBuf,

    /// Geizhals domain (geizhals.de, geizhals.at, geizhals.eu)
    #[arg(long, default_value = "geizhals.de")]
    domain: String,

    /// Shop location filter: de, at, pl, uk, eu, or "all" for no filter
    #[arg(long, default_value = "de")]
    hloc: String,

    /// Seconds to wait between requests (a random 0-1 s is added). Keep this polite.
    #[arg(long, default_value_t = 2.0)]
    delay: f64,

    /// Only keep the N cheapest offers per product (0 = all)
    #[arg(long, default_value_t = 0)]
    max_offers: usize,

    /// Save every fetched HTML page here (useful when the parser breaks)
    #[arg(long)]
    debug_dir: Option<PathBuf>,
}

#[derive(Serialize)]
struct OutRow<'a> {
    input: &'a str,
    product_name: &'a str,
    product_url: &'a str,
    shop: &'a str,
    price_eur: Option<f64>,
    shipping: &'a str,
    availability: &'a str,
    offer_url: &'a str,
    status: &'a str,
    scraped_at: &'a str,
}

struct Fetcher {
    client: wreq::Client,
    delay: f64,
    debug_dir: Option<PathBuf>,
    counter: usize,
}

impl Fetcher {
    /// GET a page, politely. Returns (final URL after redirects, body).
    async fn get(&mut self, url: &str) -> Result<(String, String)> {
        for attempt in 0..3 {
            let jitter: f64 = rand::rng().random_range(0.0..1.0);
            tokio::time::sleep(Duration::from_secs_f64(self.delay + jitter)).await;

            let resp = self.client.get(url).send().await.context("request failed")?;
            let status = resp.status();
            let final_url = resp.uri().to_string();
            let body = resp.text().await.unwrap_or_default();

            if let Some(dir) = &self.debug_dir {
                self.counter += 1;
                let _ = fs::write(dir.join(format!("{:04}.html", self.counter)), &body);
            }

            let looks_blocked = status.as_u16() == 403
                || status.as_u16() == 429
                || status.as_u16() == 503
                || body.contains("cf-chl")
                || body.to_lowercase().contains("captcha");
            if looks_blocked {
                let wait = 30 * (attempt + 1);
                eprintln!("  blocked or rate-limited (HTTP {status}), waiting {wait}s...");
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            if !status.is_success() {
                bail!("HTTP {status}");
            }
            return Ok((final_url, body));
        }
        bail!("blocked")
    }
}

fn with_hloc(url: &str, hloc: &str) -> String {
    if hloc == "all" || url.contains("hloc=") {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}hloc={hloc}")
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let mut reader = csv::Reader::from_path(&args.input)
        .with_context(|| format!("can't open {}", args.input.display()))?;
    let headers = reader.headers()?.clone();
    let col = |name: &str| headers.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (q_col, u_col) = (col("query"), col("url"));
    if q_col.is_none() && u_col.is_none() {
        bail!("input CSV needs a header row with a `query` and/or `url` column");
    }

    if let Some(dir) = &args.debug_dir {
        fs::create_dir_all(dir)?;
    }

    let client = wreq::Client::builder()
        .emulation(Emulation::Chrome137)
        .cookie_store(true)
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut fetcher = Fetcher { client, delay: args.delay, debug_dir: args.debug_dir.clone(), counter: 0 };

    let mut writer = csv::Writer::from_path(&args.output)?;
    let base = format!("https://{}/", args.domain);

    for (i, record) in reader.records().enumerate() {
        let record = record?;
        let get = |c: Option<usize>| c.and_then(|c| record.get(c)).unwrap_or("").trim().to_string();
        let (query, given_url) = (get(q_col), get(u_col));
        if query.is_empty() && given_url.is_empty() {
            continue;
        }
        let input = if given_url.is_empty() { query.clone() } else { given_url.clone() };
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        eprintln!("[{}] {}", i + 1, input);

        let write_status = |w: &mut csv::Writer<fs::File>, name: &str, url: &str, status: &str| {
            w.serialize(OutRow {
                input: &input, product_name: name, product_url: url, shop: "", price_eur: None,
                shipping: "", availability: "", offer_url: "", status, scraped_at: &now,
            })
        };

        // 1. Find the product page.
        let product_url = if !given_url.is_empty() {
            given_url.clone()
        } else {
            let search = format!(
                "{base}?fs={}",
                url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
            );
            match fetcher.get(&with_hloc(&search, &args.hloc)).await {
                // Geizhals jumps straight to the product when there's a single match (e.g. EAN).
                Ok((final_url, _)) if parse::is_product_path(&final_url) => final_url,
                Ok((_, html)) => match parse::parse_search(&html, &base).into_iter().next() {
                    Some(hit) => {
                        eprintln!("  matched: {}", hit.name);
                        hit.url
                    }
                    None => {
                        write_status(&mut writer, "", "", "not_found")?;
                        writer.flush()?;
                        continue;
                    }
                },
                Err(e) => {
                    write_status(&mut writer, "", "", &format!("error: {e}"))?;
                    writer.flush()?;
                    continue;
                }
            }
        };

        // 2. Read the offers.
        let html = match fetcher.get(&with_hloc(&product_url, &args.hloc)).await {
            Ok((_, html)) => html,
            Err(e) => {
                write_status(&mut writer, "", &product_url, &format!("error: {e}"))?;
                writer.flush()?;
                continue;
            }
        };
        let mut page = parse::parse_product(&html, &product_url);
        page.offers.sort_by(|a, b| a.price_eur.partial_cmp(&b.price_eur).unwrap_or(std::cmp::Ordering::Equal));
        if args.max_offers > 0 {
            page.offers.truncate(args.max_offers);
        }

        if page.offers.is_empty() {
            // Couldn't read the offer list; fall back to the lowest price if we have it.
            let status = match page.low_price {
                Some(_) => "lowest_price_only",
                None => "no_offers_parsed",
            };
            writer.serialize(OutRow {
                input: &input, product_name: &page.name, product_url: &product_url,
                shop: "", price_eur: page.low_price, shipping: "", availability: "",
                offer_url: "", status, scraped_at: &now,
            })?;
            eprintln!("  {status}");
        } else {
            for o in &page.offers {
                writer.serialize(OutRow {
                    input: &input, product_name: &page.name, product_url: &product_url,
                    shop: &o.shop, price_eur: o.price_eur, shipping: &o.shipping,
                    availability: &o.availability, offer_url: &o.offer_url, status: "ok",
                    scraped_at: &now,
                })?;
            }
            eprintln!("  {} offers", page.offers.len());
        }
        writer.flush()?;
    }

    eprintln!("Done: {}", args.output.display());
    Ok(())
}
