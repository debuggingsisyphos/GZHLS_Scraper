use anyhow::{Context, Result};

use crate::domain::{LookupOutcome, ProductRequest};
use crate::parse;
use crate::polite_client::PoliteClient;

pub struct Geizhals {
    client: PoliteClient,
    base_url: String,
    /// Geizhals' `hloc` code such as `de` or `at`; `None` shows shops from everywhere.
    shop_location: Option<String>,
    max_offers: usize,
}

impl Geizhals {
    pub fn new(client: PoliteClient, domain: &str, shop_location: &str, max_offers: usize) -> Self {
        Self {
            client,
            base_url: format!("https://{domain}/"),
            shop_location: (shop_location != "all").then(|| shop_location.to_string()),
            max_offers,
        }
    }

    /// Starts the session where a visitor would, which also picks up the site's cookies.
    pub async fn open_homepage(&mut self) -> Result<()> {
        let homepage = &self.base_url;
        let opened = self.client.fetch(homepage).await;
        opened.with_context(|| format!("can't open the homepage {homepage}"))?;
        Ok(())
    }

    pub async fn look_up(&mut self, request: &ProductRequest) -> LookupOutcome {
        let product_url = match request {
            ProductRequest::ProductPage { url, .. } => url.clone(),
            ProductRequest::Search(query) => match self.search(query).await {
                Ok(Some(url)) => url,
                Ok(None) => return LookupOutcome::NotFound,
                Err(error) => return failed(None, error),
            },
        };
        let page_url = self.in_shop_location(&product_url);
        match self.client.fetch(&page_url).await {
            Ok(page) => {
                let mut product = parse::product_page(&page.html, without_query(&page.final_url));
                product.keep_cheapest_offers(self.max_offers);
                LookupOutcome::Found(product)
            }
            Err(error) => failed(Some(product_url), error),
        }
    }

    /// The URL of the best matching product page.
    async fn search(&mut self, query: &str) -> Result<Option<String>> {
        let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        let search_url = self.in_shop_location(&format!("{}?fs={query}", self.base_url));
        let page = self.client.fetch(&search_url).await?;

        // With a single match, Geizhals redirects straight to the product.
        if parse::is_product_page(&page.final_url) {
            return Ok(Some(page.final_url));
        }
        let top_result = parse::top_search_result(&page.html, &self.base_url);
        Ok(top_result.map(|result| {
            eprintln!("  matched: {}", result.name);
            result.url
        }))
    }

    fn in_shop_location(&self, url: &str) -> String {
        match &self.shop_location {
            Some(location) if !url.contains("hloc=") => {
                let separator = if url.contains('?') { '&' } else { '?' };
                format!("{url}{separator}hloc={location}")
            }
            _ => url.to_string(),
        }
    }
}

/// Drops parameters such as our own `hloc`, leaving the plain product page.
fn without_query(url: &str) -> &str {
    url.split('?').next().unwrap_or_default()
}

fn failed(product_url: Option<String>, error: anyhow::Error) -> LookupOutcome {
    LookupOutcome::Failed {
        product_url,
        reason: format!("{error:#}"),
    }
}

/// Check that the parser still understands the live site. They make real requests, so they
/// are skipped by `cargo test`; run them with `cargo test -- --ignored`.
#[cfg(test)]
mod live_tests {
    use std::time::Duration;

    use super::*;
    use crate::domain::Product;

    /// Samsung's 990 Pro has been listed for years and is sold by many shops.
    const LONG_LISTED_EAN: &str = "8806094215014";
    const LONG_LISTED_NAME: &str = "Samsung SSD 990 PRO 1TB";

    async fn look_up_on_geizhals(request: ProductRequest) -> Product {
        let client = PoliteClient::new(Duration::from_secs(2), None).unwrap();
        let mut geizhals = Geizhals::new(client, "geizhals.de", "de", 0);
        geizhals.open_homepage().await.unwrap();
        match geizhals.look_up(&request).await {
            LookupOutcome::Found(product) => product,
            other => panic!("{request:?} gave status {}", other.status()),
        }
    }

    fn assert_plausible_ssd_listing(product: &Product) {
        assert!(
            product.name.to_lowercase().contains("990 pro"),
            "unexpected product {:?}",
            product.name
        );
        assert!(
            product.offers.len() >= 3,
            "only {} offers parsed",
            product.offers.len()
        );
        for offer in &product.offers {
            assert!(!offer.shop.is_empty(), "offer without shop: {offer:?}");
            assert!(
                (20.0..1000.0).contains(&offer.price_eur),
                "implausible price: {offer:?}"
            );
            assert!(
                offer.offer_url.starts_with("https://"),
                "offer without shop link: {offer:?}"
            );
        }
        assert!(
            product.lowest_price_eur.is_some(),
            "advertised lowest price not parsed"
        );
    }

    #[tokio::test]
    #[ignore = "makes requests to geizhals.de"]
    async fn finds_product_by_ean_and_reads_its_offers() {
        let product = look_up_on_geizhals(ProductRequest::Search(LONG_LISTED_EAN.into())).await;
        assert_plausible_ssd_listing(&product);
    }

    #[tokio::test]
    #[ignore = "makes requests to geizhals.de"]
    async fn finds_product_by_name_through_search_results() {
        let product = look_up_on_geizhals(ProductRequest::Search(LONG_LISTED_NAME.into())).await;
        assert_plausible_ssd_listing(&product);
    }
}
