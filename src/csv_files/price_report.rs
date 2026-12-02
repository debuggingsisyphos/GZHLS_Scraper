use std::{fs::File, io::Write, path::Path};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::domain::{LookupOutcome, Offer, Product, ProductRequest};

/// The output CSV: one row per offer, or a single status row when there are no offers.
/// Each lookup is flushed right away, so stopping the program keeps everything scraped so far.
pub struct PriceReport<W: Write> {
    writer: csv::Writer<W>,
}

#[derive(Serialize, Default)]
struct ReportRow<'a> {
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

impl PriceReport<File> {
    pub fn create(path: &Path) -> Result<Self> {
        let writer = csv::Writer::from_path(path)
            .with_context(|| format!("can't create {}", path.display()))?;
        Ok(Self { writer })
    }
}

impl<W: Write> PriceReport<W> {
    pub fn record(
        &mut self,
        request: &ProductRequest,
        outcome: &LookupOutcome,
        scraped_at: &str,
    ) -> Result<()> {
        let status = outcome.status();
        let status_row = ReportRow {
            input: request.as_input_text(),
            status: &status,
            scraped_at,
            ..Default::default()
        };

        match outcome {
            LookupOutcome::Offers(product) => {
                for offer in &product.offers {
                    self.writer
                        .serialize(offer_row(&status_row, product, offer))?;
                }
            }
            LookupOutcome::LowestPriceOnly(product) | LookupOutcome::NoOffersParsed(product) => {
                self.writer.serialize(ReportRow {
                    product_name: &product.name,
                    product_url: &product.url,
                    price_eur: product
                        .advertised_lowest_price
                        .map(|price| price.as_euros()),
                    ..status_row
                })?;
            }
            LookupOutcome::NotFound => self.writer.serialize(status_row)?,
            LookupOutcome::Failed { product_url, .. } => {
                self.writer.serialize(ReportRow {
                    product_url: product_url.as_deref().unwrap_or_default(),
                    ..status_row
                })?;
            }
        }
        Ok(self.writer.flush()?)
    }
}

fn offer_row<'a>(
    status_row: &ReportRow<'a>,
    product: &'a Product,
    offer: &'a Offer,
) -> ReportRow<'a> {
    ReportRow {
        product_name: &product.name,
        product_url: &product.url,
        shop: &offer.shop,
        price_eur: Some(offer.price.as_euros()),
        shipping: &offer.shipping,
        availability: &offer.availability,
        offer_url: &offer.offer_url,
        ..*status_row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::EuroPrice;

    fn report_for(outcome: LookupOutcome) -> String {
        let mut report = PriceReport {
            writer: csv::Writer::from_writer(Vec::new()),
        };
        let request = ProductRequest::Search("990 Pro".into());
        report
            .record(&request, &outcome, "2026-01-01 12:00:00")
            .unwrap();
        String::from_utf8(report.writer.into_inner().unwrap()).unwrap()
    }

    #[test]
    fn writes_one_row_per_offer() {
        let offer = Offer {
            shop: "Mindfactory".into(),
            price: EuroPrice::from_euros(99.9),
            shipping: "€ 6,99".into(),
            availability: "Lagernd".into(),
            offer_url: "https://geizhals.de/redir/1".into(),
        };
        let product = Product {
            name: "Samsung 990 Pro".into(),
            url: "https://geizhals.de/x-a1.html".into(),
            offers: vec![offer.clone(), offer],
            advertised_lowest_price: None,
        };
        let csv_text = report_for(LookupOutcome::Offers(product));
        let lines: Vec<&str> = csv_text.lines().collect();
        assert_eq!(
            lines[0],
            "input,product_name,product_url,shop,price_eur,shipping,availability,offer_url,status,scraped_at"
        );
        assert_eq!(
            lines[1],
            r#"990 Pro,Samsung 990 Pro,https://geizhals.de/x-a1.html,Mindfactory,99.9,"€ 6,99",Lagernd,https://geizhals.de/redir/1,ok,2026-01-01 12:00:00"#
        );
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn writes_status_row_for_failure() {
        let outcome = LookupOutcome::Failed {
            product_url: Some("https://geizhals.de/x-a1.html".into()),
            reason: "HTTP 500".into(),
        };
        let csv_text = report_for(outcome);
        assert_eq!(
            csv_text.lines().nth(1),
            Some("990 Pro,,https://geizhals.de/x-a1.html,,,,,,error: HTTP 500,2026-01-01 12:00:00")
        );
    }
}
