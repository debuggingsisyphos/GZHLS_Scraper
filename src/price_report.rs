//! The output: one row per offer, or one status row when a product has none.

use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    path::Path,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::domain::{LookupOutcome, ProductRequest, has_moved, is_error};

const COLUMNS: [&str; 11] = [
    "name",
    "input_url",
    "product_name",
    "moved_to",
    "shop",
    "price_eur",
    "shipping",
    "availability",
    "offer_url",
    "status",
    "scraped_at",
];

#[derive(Serialize, Default, Clone, Copy)]
struct ReportRow<'a> {
    name: &'a str,
    input_url: &'a str,
    product_name: &'a str,
    /// Empty unless Geizhals redirected `input_url` to a new product page.
    moved_to: &'a str,
    shop: &'a str,
    price_eur: Option<f64>,
    shipping: &'a str,
    availability: &'a str,
    offer_url: &'a str,
    status: &'a str,
    scraped_at: &'a str,
}

/// What the report says about one product: enough to skip it, spot a move or list it for fixing.
#[derive(Deserialize, Clone)]
pub struct FinishedLookup {
    pub input_url: String,
    pub moved_to: String,
    pub status: String,
}

pub struct PriceReport {
    writer: csv::Writer<File>,
}

impl PriceReport {
    pub fn create(path: &Path) -> Result<Self> {
        let mut writer = csv::Writer::from_path(path)
            .with_context(|| format!("can't create {}", path.display()))?;
        writer.write_record(COLUMNS)?;
        writer.flush()?;
        Self::append_to(path)
    }

    /// Continues a report from an earlier run. Rows that ended in an error are dropped so they
    /// are tried again, and so are rows for URLs no longer in the input.
    pub fn resume(path: &Path, input_urls: &HashSet<&str>) -> Result<Self> {
        if !path.exists() {
            return Self::create(path);
        }
        let mut reader = csv::Reader::from_path(path)?;
        if reader.headers()?.iter().ne(COLUMNS) {
            bail!(
                "{} isn't a report from this version of the tool; use --fresh",
                path.display()
            );
        }
        let headers = reader.headers()?.clone();
        let mut kept = Vec::new();
        for record in reader.records() {
            let record = record?;
            let row: FinishedLookup = record.deserialize(Some(&headers))?;
            if !is_error(&row.status) && input_urls.contains(row.input_url.as_str()) {
                kept.push(record);
            }
        }
        let mut writer = csv::Writer::from_path(path)?;
        writer.write_record(&headers)?;
        for record in &kept {
            writer.write_record(record)?;
        }
        writer.flush()?;
        Self::append_to(path)
    }

    fn append_to(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().append(true).open(path)?;
        let writer = csv::WriterBuilder::new()
            .has_headers(false)
            .from_writer(file);
        Ok(Self { writer })
    }

    /// Flushes right away, so stopping the program keeps everything scraped so far.
    pub fn write(&mut self, request: &ProductRequest, outcome: &LookupOutcome) -> Result<()> {
        let scraped_at = jiff::ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let status = outcome.status();
        let row = ReportRow {
            name: &request.name,
            input_url: &request.url,
            status: &status,
            scraped_at: &scraped_at,
            ..Default::default()
        };
        let LookupOutcome::Found(product) = outcome else {
            self.writer.serialize(row)?;
            return Ok(self.writer.flush()?);
        };

        let row = ReportRow {
            product_name: &product.name,
            moved_to: if has_moved(&request.url, &product.url) {
                &product.url
            } else {
                ""
            },
            ..row
        };
        if product.offers.is_empty() {
            let price_eur = product.lowest_price_eur;
            self.writer.serialize(ReportRow { price_eur, ..row })?;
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
        Ok(self.writer.flush()?)
    }
}

/// One entry per looked-up URL, however many offer rows it has.
pub fn finished_lookups(path: &Path) -> Result<Vec<FinishedLookup>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let mut lookups = Vec::new();
    for row in csv::Reader::from_path(path)?.deserialize::<FinishedLookup>() {
        let row = row?;
        if seen.insert(row.input_url.clone()) {
            lookups.push(row);
        }
    }
    Ok(lookups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Offer, Product};

    fn request(url: &str) -> ProductRequest {
        ProductRequest {
            line: 2,
            name: "Thing".into(),
            url: url.into(),
        }
    }

    #[test]
    fn resume_keeps_finished_lookups_and_retries_errors() {
        let dir = std::env::temp_dir().join(format!("price-report-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prices.csv");
        let (ok, failed, removed) = (
            "https://geizhals.de/a-a1.html",
            "https://geizhals.de/b-a2.html",
            "https://geizhals.de/c-a3.html",
        );

        let mut report = PriceReport::create(&path).unwrap();
        let offer = |price_eur| Offer {
            price_eur,
            ..Default::default()
        };
        let product = Product {
            url: ok.into(),
            offers: vec![offer(1.0), offer(2.0)],
            ..Default::default()
        };
        report
            .write(&request(ok), &LookupOutcome::Found(product))
            .unwrap();
        report
            .write(&request(failed), &LookupOutcome::Failed("timeout".into()))
            .unwrap();
        report
            .write(&request(removed), &LookupOutcome::Gone)
            .unwrap();
        drop(report);

        let input_urls = HashSet::from([ok, failed]);
        drop(PriceReport::resume(&path, &input_urls).unwrap());
        let finished = finished_lookups(&path).unwrap();
        let urls: Vec<_> = finished.iter().map(|f| f.input_url.as_str()).collect();
        assert_eq!(urls, [ok]);
        assert_eq!(finished[0].moved_to, "", "same page, so not moved");
        let offer_rows = csv::Reader::from_path(&path).unwrap().records().count();
        assert_eq!(offer_rows, 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
