use std::{fs::File, io::Read, path::Path};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::domain::{LookupOutcome, ProductRequest};

#[derive(Deserialize)]
struct InputRow {
    #[serde(default)]
    query: String,
    #[serde(default)]
    url: String,
}

/// Needs a header row with a `query` column, a `url` column, or both. Blank rows are skipped.
pub fn read_requests(path: &Path) -> Result<Vec<ProductRequest>> {
    let file = File::open(path).with_context(|| format!("can't open {}", path.display()))?;
    requests_from(file)
}

fn requests_from(input: impl Read) -> Result<Vec<ProductRequest>> {
    let mut reader = csv::Reader::from_reader(input);
    let headers: csv::StringRecord = reader
        .headers()?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    if !headers.iter().any(|h| h == "query" || h == "url") {
        bail!("input CSV needs a header row with a `query` and/or `url` column");
    }
    reader.set_headers(headers);

    let mut requests = Vec::new();
    for row in reader.deserialize::<InputRow>() {
        let row = row?;
        requests.extend(ProductRequest::new(&row.query, &row.url));
    }
    Ok(requests)
}

#[derive(Serialize, Default, Clone, Copy)]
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

/// One row per offer, or one status row when there are none.
pub struct PriceReport {
    writer: csv::Writer<File>,
}

impl PriceReport {
    pub fn create(path: &Path) -> Result<Self> {
        let writer = csv::Writer::from_path(path)
            .with_context(|| format!("can't create {}", path.display()))?;
        Ok(Self { writer })
    }

    /// Flushes right away, so stopping the program keeps everything scraped so far.
    pub fn write(&mut self, request: &ProductRequest, outcome: &LookupOutcome) -> Result<()> {
        let scraped_at = jiff::ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let status = outcome.status();
        let row = ReportRow {
            input: request.input(),
            status: &status,
            scraped_at: &scraped_at,
            ..Default::default()
        };

        match outcome {
            LookupOutcome::Found(product) => {
                let row = ReportRow {
                    product_name: &product.name,
                    product_url: &product.url,
                    ..row
                };
                if product.offers.is_empty() {
                    self.writer.serialize(ReportRow {
                        price_eur: product.lowest_price_eur,
                        ..row
                    })?;
                }
                for offer in &product.offers {
                    self.writer.serialize(ReportRow {
                        shop: &offer.shop,
                        price_eur: Some(offer.price_eur),
                        shipping: &offer.shipping,
                        availability: &offer.availability,
                        offer_url: &offer.offer_url,
                        ..row
                    })?;
                }
            }
            LookupOutcome::NotFound => self.writer.serialize(row)?,
            LookupOutcome::Failed { product_url, .. } => {
                self.writer.serialize(ReportRow {
                    product_url: product_url.as_deref().unwrap_or_default(),
                    ..row
                })?;
            }
        }
        Ok(self.writer.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_requests_with_any_header_case() {
        let csv_text = " Query ,URL\n990 Pro,\n,\n,https://geizhals.de/x-a1.html\n";
        let requests = requests_from(csv_text.as_bytes()).unwrap();
        let product_page = ProductRequest::ProductPage {
            url: "https://geizhals.de/x-a1.html".into(),
            label: String::new(),
        };
        assert_eq!(
            requests,
            [ProductRequest::Search("990 Pro".into()), product_page]
        );
    }

    #[test]
    fn example_csv_is_a_valid_template() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("example.csv");
        assert_eq!(read_requests(&example).unwrap().len(), 3);
    }
}
