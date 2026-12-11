mod csv_files;
mod domain;
mod geizhals;
mod parse;
mod polite_client;

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use clap::Parser;

use domain::LookupOutcome;
use geizhals::Geizhals;
use polite_client::PoliteClient;

/// Look up hardware prices on Geizhals: CSV of products in, CSV of shop offers out.
///
/// The input CSV needs a header row with a `query` column (product name, EAN or
/// manufacturer part number) and/or a `url` column (a Geizhals product page,
/// which skips the search step and avoids mismatches).
#[derive(Parser)]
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

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let delay =
        Duration::try_from_secs_f64(args.delay).context("--delay must be zero or more seconds")?;
    let requests = csv_files::read_requests(&args.input)?;
    let client = PoliteClient::new(delay, args.debug_dir)?;
    let mut geizhals = Geizhals::new(client, &args.domain, &args.hloc, args.max_offers);
    geizhals.open_homepage().await?;
    let mut report = csv_files::PriceReport::create(&args.output)?;

    for (index, request) in requests.iter().enumerate() {
        eprintln!("[{}] {}", index + 1, request.input());
        let outcome = geizhals.look_up(request).await;
        match &outcome {
            LookupOutcome::Found(product) if !product.offers.is_empty() => {
                eprintln!("  {} offers", product.offers.len())
            }
            other => eprintln!("  {}", other.status()),
        }
        report.write(request, &outcome)?;
    }

    eprintln!("Done: {}", args.output.display());
    Ok(())
}
