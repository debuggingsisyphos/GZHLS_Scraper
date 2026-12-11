use anyhow::{Context, Result, bail};

use crate::domain::{LookupOutcome, ProductRequest, product_id, without_query};
use crate::parse;
use crate::polite_client::{Blocked, PoliteClient};

pub struct Geizhals {
    client: PoliteClient,
    /// Geizhals' `hloc` code such as `de` or `at`; `None` shows shops from everywhere.
    shop_location: Option<String>,
    max_offers: usize,
}

impl Geizhals {
    pub fn new(client: PoliteClient, shop_location: &str, max_offers: usize) -> Self {
        Self {
            client,
            shop_location: (shop_location != "all").then(|| shop_location.to_string()),
            max_offers,
        }
    }

    /// Starts the session where a visitor would, which also picks up the site's cookies.
    pub async fn open_homepage(&mut self, any_page: &str) -> Result<()> {
        let homepage = url::Url::parse(any_page)?.join("/")?.to_string();
        let page = self.client.fetch(&homepage).await;
        let page = page.with_context(|| format!("can't open the homepage {homepage}"))?;
        if !(200..300).contains(&page.status) {
            bail!("can't open the homepage {homepage}: HTTP {}", page.status);
        }
        Ok(())
    }

    /// Fails only when Geizhals blocks us, which ends the run.
    pub async fn look_up(&mut self, request: &ProductRequest) -> Result<LookupOutcome> {
        let page = match self
            .client
            .fetch(&self.in_shop_location(&request.url))
            .await
        {
            Ok(page) => page,
            Err(error) if error.is::<Blocked>() => return Err(error),
            Err(error) => return Ok(LookupOutcome::Failed(format!("{error:#}"))),
        };
        let final_url = without_query(&page.final_url);
        // A removed product may also redirect to its category instead of answering 404.
        let outcome = if matches!(page.status, 404 | 410) || product_id(final_url).is_none() {
            LookupOutcome::Gone
        } else if !(200..300).contains(&page.status) {
            LookupOutcome::Failed(format!("HTTP {}", page.status))
        } else {
            let mut product = parse::product_page(&page.html, final_url);
            product.keep_cheapest_offers(self.max_offers);
            LookupOutcome::Found(product)
        };
        Ok(outcome)
    }

    fn in_shop_location(&self, url: &str) -> String {
        let page = without_query(url);
        match &self.shop_location {
            Some(location) => format!("{page}?hloc={location}"),
            None => page.to_string(),
        }
    }
}

/// Check that the parser still understands the live site. They make real requests, so they
/// are skipped by `cargo test`; run them with `cargo test -- --ignored`.
#[cfg(test)]
mod live_tests {
    use std::time::Duration;

    use super::*;

    /// A popular CPU that is sold by many shops and should stay listed for years.
    const LONG_LISTED_PRODUCT: &str =
        "https://geizhals.de/amd-ryzen-7-9800x3d-100-100001084wof-a3336051.html";

    #[tokio::test]
    #[ignore = "makes requests to geizhals.de"]
    async fn reads_offers_of_a_long_listed_product() {
        let client = PoliteClient::new(Duration::from_secs(2), None).unwrap();
        let mut geizhals = Geizhals::new(client, "de", 0);
        geizhals.open_homepage(LONG_LISTED_PRODUCT).await.unwrap();
        let request = ProductRequest {
            line: 2,
            name: String::new(),
            url: LONG_LISTED_PRODUCT.into(),
        };
        let product = match geizhals.look_up(&request).await.unwrap() {
            LookupOutcome::Found(product) => product,
            other => panic!("lookup gave status {}", other.status()),
        };

        let name = product.name.to_lowercase();
        assert!(name.contains("9800x3d"), "unexpected product {name:?}");
        let offers = &product.offers;
        assert!(offers.len() >= 3, "only {} offers parsed", offers.len());
        for offer in offers {
            assert!(!offer.shop.is_empty(), "offer without shop: {offer:?}");
            let plausible = (50.0..2000.0).contains(&offer.price_eur);
            assert!(plausible, "implausible price: {offer:?}");
            let links_to_shop = offer.offer_url.starts_with("https://");
            assert!(links_to_shop, "offer without shop link: {offer:?}");
        }
        let lowest_price = product.lowest_price_eur;
        assert!(lowest_price.is_some(), "advertised lowest price not parsed");
    }
}
