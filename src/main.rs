mod domain;
mod fix_list;
mod geizhals;
mod input_file;
mod parse;
mod polite_client;
mod price_report;
mod progress;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::Parser;

use domain::{
    CheckedInput, LookupOutcome, NeedsFixing, ProductRequest, UrlChange, has_moved, url_problem,
};
use geizhals::Geizhals;
use input_file::InputFile;
use polite_client::PoliteClient;
use price_report::{FinishedLookup, PriceReport};
use progress::Progress;

/// Look up prices on Geizhals: a CSV of product pages in, a CSV of shop offers out.
///
/// The input CSV needs a header row with a `url` column (Geizhals product pages) and may
/// have a `name` column for your own product names. Other columns are left alone.
#[derive(Parser)]
#[command(version, about)]
enum Command {
    /// Read the offers of every product in the list
    Scrape(ScrapeArgs),
    /// Check the list for unusable or duplicate rows, without making any requests
    Check {
        /// Input CSV file
        input: PathBuf,
    },
    /// Copy the URLs filled in under `new_url` into the product list (keeps a .bak copy)
    ApplyFixes {
        /// The fix list written by `scrape`
        fixes: PathBuf,
        /// The product list to update
        input: PathBuf,
    },
}

#[derive(clap::Args)]
struct ScrapeArgs {
    /// Input CSV file
    input: PathBuf,

    /// Output CSV file
    #[arg(short, long, default_value = "prices.csv")]
    output: PathBuf,

    /// Where to list rows that need a new URL
    #[arg(long, default_value = "needs_fixing.csv")]
    fixes: PathBuf,

    /// Continue an earlier run, skipping products already in the output file
    #[arg(long, conflicts_with = "fresh")]
    resume: bool,

    /// Overwrite an existing output file
    #[arg(long)]
    fresh: bool,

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
    match Command::parse() {
        Command::Scrape(args) => scrape(args).await,
        Command::Check { input } => {
            let products = InputFile::read(&input)?;
            print_check(&input, &CheckedInput::new(products.requests()));
            Ok(())
        }
        Command::ApplyFixes { fixes, input } => apply_fixes(&fixes, &input),
    }
}

async fn scrape(args: ScrapeArgs) -> Result<()> {
    let delay =
        Duration::try_from_secs_f64(args.delay).context("--delay must be zero or more seconds")?;
    let products = InputFile::read(&args.input)?;
    let checked = CheckedInput::new(products.requests());
    print_check(&args.input, &checked);

    let input_urls: HashSet<&str> = checked.usable.iter().map(|r| r.url.as_str()).collect();
    let mut report = if args.resume {
        PriceReport::resume(&args.output, &input_urls)?
    } else if args.output.exists() && !args.fresh {
        let output = args.output.display();
        bail!(
            "{output} already exists: add --resume to continue that run, or --fresh to start over"
        );
    } else {
        PriceReport::create(&args.output)?
    };
    let finished = price_report::finished_lookups(&args.output)?;
    let done: HashSet<&str> = finished.iter().map(|f| f.input_url.as_str()).collect();
    let to_do: Vec<_> = checked
        .usable
        .iter()
        .filter(|r| !done.contains(r.url.as_str()))
        .collect();
    if !done.is_empty() {
        eprintln!(
            "Resuming: {} products done, {} to go",
            done.len(),
            to_do.len()
        );
    }

    let stopped = match to_do.first() {
        Some(first) => {
            let client = PoliteClient::new(delay, args.debug_dir.clone())?;
            let geizhals = Geizhals::new(client, &args.hloc, args.max_offers);
            look_up_all(geizhals, &first.url, &to_do, &mut report)
                .await
                .err()
        }
        None => None,
    };
    drop(report);

    finish(&args, products, checked)?;
    match stopped {
        Some(error) => Err(error.context(format!(
            "stopped early; everything so far is saved in {}. Run again later with --resume",
            args.output.display()
        ))),
        None => Ok(()),
    }
}

/// Stops at the first request Geizhals refuses; everything before it is in the report.
async fn look_up_all(
    mut geizhals: Geizhals,
    first_url: &str,
    to_do: &[&ProductRequest],
    report: &mut PriceReport,
) -> Result<()> {
    geizhals.open_homepage(first_url).await?;
    let mut progress = Progress::new(to_do.len());
    for request in to_do {
        eprintln!("{} {}", progress.next(), request.label());
        let outcome = geizhals.look_up(request).await?;
        eprintln!("  {}", describe(&request.url, &outcome));
        report.write(request, &outcome)?;
    }
    Ok(())
}

fn describe(input_url: &str, outcome: &LookupOutcome) -> String {
    let mut text = match outcome {
        LookupOutcome::Found(product) if !product.offers.is_empty() => {
            format!("{} offers", product.offers.len())
        }
        other => other.status(),
    };
    if let LookupOutcome::Found(product) = outcome
        && has_moved(input_url, &product.url)
    {
        text += &format!(", moved to {}", product.url);
    }
    text
}

/// Writes the fix list and the corrected input, and sums up the run.
fn finish(args: &ScrapeArgs, mut products: InputFile, checked: CheckedInput) -> Result<()> {
    let finished = price_report::finished_lookups(&args.output)?;
    let finished_by_url: HashMap<&str, &FinishedLookup> =
        finished.iter().map(|f| (f.input_url.as_str(), f)).collect();

    let mut statuses = BTreeMap::new();
    let mut fixes = checked.unusable;
    let mut moves = Vec::new();
    for request in &checked.usable {
        let Some(lookup) = finished_by_url.get(request.url.as_str()) else {
            continue;
        };
        let status = lookup.status.split(':').next().unwrap_or_default();
        *statuses.entry(status.to_string()).or_insert(0) += 1;
        if domain::status_needs_fixing(&lookup.status) {
            let problem = lookup.status.clone();
            fixes.push(NeedsFixing {
                request: request.clone(),
                problem,
            });
        } else if has_moved(&request.url, &lookup.product_url) {
            let (line, old_url) = (request.line, request.url.clone());
            moves.push(UrlChange {
                line,
                old_url,
                new_url: lookup.product_url.clone(),
            });
        }
    }
    fixes.sort_by_key(|fix| fix.request.line);

    if !statuses.is_empty() {
        let counts: Vec<_> = statuses
            .iter()
            .map(|(status, n)| format!("{n} {status}"))
            .collect();
        let (n, output) = (finished_by_url.len(), args.output.display());
        eprintln!(
            "\nPrices for {n} products in {output}: {}",
            counts.join(", ")
        );
    }
    fix_list::write(&args.fixes, &fixes)?;
    if !fixes.is_empty() {
        eprintln!(
            "{} rows need a new URL: fill in `new_url` in {}, then run\n  geizhals-csv apply-fixes {} {}",
            fixes.len(),
            args.fixes.display(),
            args.fixes.display(),
            args.input.display()
        );
    }
    if !moves.is_empty() {
        let updated = updated_path(&args.input);
        products.replace_urls(&moves);
        products.write(&updated)?;
        eprintln!(
            "{} products moved to a new URL; {} has the new URLs, use it in place of {}",
            moves.len(),
            updated.display(),
            args.input.display()
        );
    }
    Ok(())
}

/// `products.csv` becomes `products.updated.csv`.
fn updated_path(input: &Path) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    input.with_file_name(format!("{stem}.updated.csv"))
}

/// Long lists can have hundreds of problems; the fix list has them all.
const PROBLEMS_SHOWN: usize = 20;

fn print_check(input: &Path, checked: &CheckedInput) {
    let (unusable, duplicates) = (checked.unusable.len(), checked.duplicates.len());
    eprintln!(
        "{}: {} products, {unusable} unusable rows, {duplicates} duplicates",
        input.display(),
        checked.usable.len()
    );
    let unusable_lines = checked
        .unusable
        .iter()
        .map(|NeedsFixing { request, problem }| {
            format!("  line {}: {problem} ({})", request.line, request.label())
        });
    let duplicate_lines = checked
        .duplicates
        .iter()
        .map(|(line, first)| format!("  line {line}: same product as line {first}, skipped"));
    let mut lines = unusable_lines.chain(duplicate_lines);
    for line in lines.by_ref().take(PROBLEMS_SHOWN) {
        eprintln!("{line}");
    }
    let more = lines.count();
    if more > 0 {
        eprintln!("  ... and {more} more; a scrape lists every unusable row in the fix list");
    }
}

fn apply_fixes(fixes: &Path, input: &Path) -> Result<()> {
    let (usable, unusable): (Vec<_>, Vec<_>) = fix_list::read_changes(fixes)?
        .into_iter()
        .partition(|change| url_problem(&change.new_url).is_none());
    for change in &unusable {
        let problem = url_problem(&change.new_url).unwrap_or_default();
        eprintln!(
            "line {}: skipped, new_url is {problem}: {}",
            change.line, change.new_url
        );
    }
    if usable.is_empty() {
        eprintln!(
            "No usable `new_url` filled in {}; nothing changed",
            fixes.display()
        );
        return Ok(());
    }

    let mut products = InputFile::read(input)?;
    let skipped = products.replace_urls(&usable);
    for change in &skipped {
        eprintln!(
            "line {}: skipped, it no longer has the URL {:?}",
            change.line, change.old_url
        );
    }
    let backup = input.with_extension("csv.bak");
    fs::copy(input, &backup).with_context(|| format!("can't back up to {}", backup.display()))?;
    products.write(input)?;
    eprintln!(
        "Updated {} URLs in {} (previous version: {})",
        usable.len() - skipped.len(),
        input.display(),
        backup.display()
    );
    Ok(())
}
