use std::{path::PathBuf, time::Duration};

use clap::Parser;

use crate::geizhals::ShopLocation;

/// Look up hardware prices on Geizhals: CSV of products in, CSV of shop offers out.
///
/// The input CSV needs a header row with a `query` column (product name, EAN or
/// manufacturer part number) and/or a `url` column (a Geizhals product page,
/// which skips the search step and avoids mismatches).
#[derive(Parser, Debug)]
#[command(version, about)]
pub struct CommandLineArguments {
    /// Input CSV file
    pub input: PathBuf,

    /// Output CSV file
    #[arg(short, long, default_value = "prices.csv")]
    pub output: PathBuf,

    /// Geizhals domain (geizhals.de, geizhals.at, geizhals.eu)
    #[arg(long, default_value = "geizhals.de")]
    pub domain: String,

    /// Shop location filter: de, at, pl, uk, eu, or "all" for no filter
    #[arg(long = "hloc", default_value = "de")]
    pub shop_location: ShopLocation,

    /// Seconds to wait between requests (a random 0-1 s is added). Keep this polite.
    #[arg(long = "delay", default_value = "2.0", value_parser = parse_seconds)]
    pub delay_between_requests: Duration,

    /// Only keep the N cheapest offers per product (0 = all)
    #[arg(long, default_value_t = 0)]
    pub max_offers: usize,

    /// Save every fetched HTML page here (useful when the parser breaks)
    #[arg(long)]
    pub debug_dir: Option<PathBuf>,
}

fn parse_seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text
        .parse()
        .map_err(|_| format!("`{text}` is not a number of seconds"))?;
    Duration::try_from_secs_f64(seconds)
        .map_err(|_| format!("`{text}` must be zero or more seconds"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_accepts_fractional_seconds() {
        assert_eq!(parse_seconds("1.5"), Ok(Duration::from_millis(1500)));
    }

    #[test]
    fn delay_rejects_negative_seconds() {
        assert!(parse_seconds("-1").is_err());
    }

    #[test]
    fn arguments_are_consistent() {
        use clap::CommandFactory;
        CommandLineArguments::command().debug_assert();
    }
}
