#[derive(Debug, PartialEq)]
pub enum ProductRequest {
    /// Product name, EAN or manufacturer part number.
    Search(String),
    /// A query given alongside the URL is only the user's label for the product.
    ProductPage { url: String, label: String },
}

impl ProductRequest {
    /// A product page wins over a query, because it can't match the wrong product.
    pub fn new(query: &str, url: &str) -> Option<Self> {
        let (query, url) = (query.trim().to_string(), url.trim().to_string());
        if !url.is_empty() {
            Some(Self::ProductPage { url, label: query })
        } else if !query.is_empty() {
            Some(Self::Search(query))
        } else {
            None
        }
    }

    /// How the report names this request: the query, else the URL.
    pub fn input(&self) -> &str {
        match self {
            Self::Search(query) => query,
            Self::ProductPage { label, .. } if !label.is_empty() => label,
            Self::ProductPage { url, .. } => url,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Offer {
    pub shop: String,
    pub price_eur: f64,
    pub shipping: String,
    pub availability: String,
    pub offer_url: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Product {
    pub name: String,
    pub url: String,
    pub offers: Vec<Offer>,
    /// Advertised by Geizhals itself, so it is known even when the offer list can't be parsed.
    pub lowest_price_eur: Option<f64>,
}

impl Product {
    /// `max_offers` 0 keeps all offers.
    pub fn keep_cheapest_offers(&mut self, max_offers: usize) {
        self.offers
            .sort_by(|a, b| a.price_eur.total_cmp(&b.price_eur));
        if max_offers > 0 {
            self.offers.truncate(max_offers);
        }
    }
}

pub enum LookupOutcome {
    Found(Product),
    NotFound,
    Failed {
        product_url: Option<String>,
        reason: String,
    },
}

impl LookupOutcome {
    pub fn status(&self) -> String {
        match self {
            Self::Found(product) if !product.offers.is_empty() => "ok".into(),
            Self::Found(product) if product.lowest_price_eur.is_some() => {
                "lowest_price_only".into()
            }
            Self::Found(_) => "no_offers_parsed".into(),
            Self::NotFound => "not_found".into(),
            Self::Failed { reason, .. } => format!("error: {reason}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_page_wins_over_query() {
        let url = "https://geizhals.de/x-a1.html";
        let request = ProductRequest::new("990 Pro", url).unwrap();
        assert_eq!(
            request,
            ProductRequest::ProductPage {
                url: url.into(),
                label: "990 Pro".into()
            }
        );
        assert_eq!(request.input(), "990 Pro");
        assert_eq!(ProductRequest::new("", url).unwrap().input(), url);
        assert_eq!(
            ProductRequest::new(" 990 Pro ", ""),
            Some(ProductRequest::Search("990 Pro".into()))
        );
        assert_eq!(ProductRequest::new(" ", ""), None);
    }

    #[test]
    fn keeps_cheapest_offers() {
        let offer = |price_eur| Offer {
            price_eur,
            ..Offer::default()
        };
        let mut product = Product {
            offers: vec![offer(30.0), offer(10.0), offer(20.0)],
            ..Product::default()
        };
        product.keep_cheapest_offers(2);
        assert_eq!(product.offers, [offer(10.0), offer(20.0)]);
    }
}
