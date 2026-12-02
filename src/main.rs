mod cli;
mod csv_files;
mod domain;
mod geizhals;
mod price_lookup;

use anyhow::Result;
use clap::Parser;

use cli::CommandLineArguments;
use csv_files::{PriceReport, ProductRequestFile};
use domain::OfferLimit;
use geizhals::{GeizhalsSite, PageArchive, PoliteClient};
use price_lookup::PriceLookup;

#[tokio::main]
async fn main() -> Result<()> {
    let arguments = CommandLineArguments::parse();

    let product_requests = ProductRequestFile::open(&arguments.input)?;
    let page_archive = arguments.debug_dir.map(PageArchive::create).transpose()?;
    let client = PoliteClient::new(arguments.delay_between_requests, page_archive)?;
    let site = GeizhalsSite::new(&arguments.domain, arguments.shop_location);
    let mut price_lookup = PriceLookup::new(
        client,
        site,
        OfferLimit::from_max_offers(arguments.max_offers),
    );
    let mut price_report = PriceReport::create(&arguments.output)?;

    for numbered_request in product_requests.requests() {
        let numbered_request = numbered_request?;
        let request = &numbered_request.request;
        let scraped_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        eprintln!(
            "[{}] {}",
            numbered_request.row_number,
            request.as_input_text()
        );

        let outcome = price_lookup.look_up(request).await;
        eprintln!("  {}", outcome.summary());
        price_report.record(request, &outcome, &scraped_at)?;
    }

    eprintln!("Done: {}", arguments.output.display());
    Ok(())
}
