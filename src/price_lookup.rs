use anyhow::Result;

use crate::domain::{LookupOutcome, OfferLimit, ProductRequest};
use crate::geizhals::{
    GeizhalsSite, PoliteClient, is_product_page_url, parse_product_page, parse_search_results,
};

pub struct PriceLookup {
    client: PoliteClient,
    site: GeizhalsSite,
    offer_limit: OfferLimit,
}

impl PriceLookup {
    pub fn new(client: PoliteClient, site: GeizhalsSite, offer_limit: OfferLimit) -> Self {
        Self {
            client,
            site,
            offer_limit,
        }
    }

    pub async fn look_up(&mut self, request: &ProductRequest) -> LookupOutcome {
        let product_url = match request {
            ProductRequest::ProductPage(url) => url.clone(),
            ProductRequest::Search(query) => match self.find_product_url(query).await {
                Ok(Some(url)) => url,
                Ok(None) => return LookupOutcome::NotFound,
                Err(error) => {
                    return LookupOutcome::Failed {
                        product_url: None,
                        reason: format!("{error:#}"),
                    };
                }
            },
        };
        self.read_offers(product_url).await
    }

    async fn find_product_url(&mut self, query: &str) -> Result<Option<String>> {
        let search_page = self.client.fetch(&self.site.search_url(query)).await?;

        // Geizhals skips the result list and redirects to the product when there is a single match.
        if is_product_page_url(&search_page.final_url) {
            return Ok(Some(search_page.final_url));
        }

        let best_match = parse_search_results(&search_page.html, self.site.base_url())
            .into_iter()
            .next();
        Ok(best_match.map(|result| {
            eprintln!("  matched: {}", result.name);
            result.url
        }))
    }

    async fn read_offers(&mut self, product_url: String) -> LookupOutcome {
        let located_url = self.site.restricted_to_shop_location(&product_url);
        match self.client.fetch(&located_url).await {
            Ok(page) => {
                let mut product = parse_product_page(&page.html, &product_url);
                product.keep_cheapest_offers(self.offer_limit);
                LookupOutcome::from_product(product)
            }
            Err(error) => LookupOutcome::Failed {
                product_url: Some(product_url),
                reason: format!("{error:#}"),
            },
        }
    }
}
