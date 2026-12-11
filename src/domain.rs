use std::collections::{HashMap, hash_map::Entry};

/// One product from the user's list.
#[derive(Debug, Clone, PartialEq)]
pub struct ProductRequest {
    /// Line in the input file, so problems can be found there.
    pub line: u64,
    /// The user's own name for the product; may be empty.
    pub name: String,
    pub url: String,
}

impl ProductRequest {
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.url
        } else {
            &self.name
        }
    }
}

/// A row that can't be looked up until the user gives it a working URL.
pub struct NeedsFixing {
    pub request: ProductRequest,
    pub problem: String,
}

/// A URL to swap in the input file. The old URL guards against a file edited in the meantime.
pub struct UrlChange {
    pub line: u64,
    pub old_url: String,
    pub new_url: String,
}

/// The input list sorted out before any request is made.
#[derive(Default)]
pub struct CheckedInput {
    pub usable: Vec<ProductRequest>,
    pub unusable: Vec<NeedsFixing>,
    /// Line of the skipped row, and line of the first row with the same product.
    pub duplicates: Vec<(u64, u64)>,
}

impl CheckedInput {
    pub fn new(requests: Vec<ProductRequest>) -> Self {
        let mut checked = Self::default();
        let mut first_line_of_product = HashMap::new();
        for request in requests {
            if let Some(problem) = url_problem(&request.url) {
                let problem = problem.to_string();
                checked.unusable.push(NeedsFixing { request, problem });
                continue;
            }
            let id = product_id(&request.url).unwrap_or_default().to_string();
            match first_line_of_product.entry(id) {
                Entry::Occupied(first) => checked.duplicates.push((request.line, *first.get())),
                Entry::Vacant(slot) => {
                    slot.insert(request.line);
                    checked.usable.push(request);
                }
            }
        }
        checked
    }
}

/// Why a URL can't be a Geizhals product page, if it can't.
pub fn url_problem(url: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(url).ok();
    let host = parsed.as_ref().and_then(|url| url.host_str());
    if url.is_empty() {
        Some("no URL")
    } else if !host.is_some_and(|host| host.trim_start_matches("www.").starts_with("geizhals.")) {
        Some("not a Geizhals link")
    } else if product_id(url).is_none() {
        Some("not a product page (those end in -a<number>.html)")
    } else {
        None
    }
}

/// Product pages look like `https://geizhals.de/some-name-a1234567.html`; the number is the product.
pub fn product_id(url: &str) -> Option<&str> {
    let (_, id) = without_query(url)
        .strip_suffix(".html")?
        .rsplit_once("-a")?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

pub fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default()
}

/// Geizhals redirected the user's URL, usually because the product was renamed.
pub fn has_moved(input_url: &str, product_url: &str) -> bool {
    !product_url.is_empty() && product_url != without_query(input_url)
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
    /// Where the product page ended up after redirects.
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
    /// Geizhals no longer has this product page.
    Gone,
    Failed(String),
}

impl LookupOutcome {
    pub fn status(&self) -> String {
        match self {
            Self::Found(product) if !product.offers.is_empty() => "ok".into(),
            Self::Found(product) if product.lowest_price_eur.is_some() => {
                "lowest_price_only".into()
            }
            Self::Found(_) => "no_offers".into(),
            Self::Gone => "gone".into(),
            Self::Failed(reason) => format!("error: {reason}"),
        }
    }
}

/// Gone products and failed lookups need a new URL; the others have their prices.
pub fn status_needs_fixing(status: &str) -> bool {
    status == "gone" || is_error(status)
}

pub fn is_error(status: &str) -> bool {
    status.starts_with("error")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(line: u64, url: &str) -> ProductRequest {
        let name = String::new();
        ProductRequest {
            line,
            name,
            url: url.into(),
        }
    }

    #[test]
    fn product_ids() {
        let url = "https://geizhals.de/asus-prime-radeon-rx-9070-xt-oc-a3430251.html";
        assert_eq!(product_id(url), Some("3430251"));
        assert_eq!(
            product_id("https://geizhals.de/x-a1.html?hloc=de#offerlist"),
            Some("1")
        );
        assert_eq!(product_id("https://geizhals.de/?cat=gra16_512"), None);
        assert_eq!(product_id("https://geizhals.de/some-page.html"), None);
    }

    #[test]
    fn sorts_out_unusable_and_duplicate_rows() {
        let checked = CheckedInput::new(vec![
            request(2, "https://geizhals.de/ssd-a1.html"),
            request(3, ""),
            request(4, "https://example.com/ssd-a1.html"),
            request(5, "https://geizhals.de/?cat=ssd"),
            request(6, "https://geizhals.at/renamed-ssd-a1.html#offerlist"),
            request(7, "https://www.geizhals.eu/gpu-a2.html"),
        ]);
        let usable_lines: Vec<_> = checked.usable.iter().map(|r| r.line).collect();
        assert_eq!(usable_lines, [2, 7]);
        let problems: Vec<_> = checked.unusable.iter().map(|u| u.request.line).collect();
        assert_eq!(problems, [3, 4, 5]);
        assert_eq!(checked.duplicates, [(6, 2)]);
    }

    #[test]
    fn notices_moved_pages() {
        let url = "https://geizhals.de/old-name-a1.html?hloc=de";
        assert!(!has_moved(url, "https://geizhals.de/old-name-a1.html"));
        assert!(has_moved(url, "https://geizhals.de/new-name-a1.html"));
        assert!(!has_moved(url, ""));
    }

    #[test]
    fn keeps_cheapest_offers() {
        let offer = |price_eur| Offer {
            price_eur,
            ..Default::default()
        };
        let mut product = Product {
            offers: vec![offer(30.0), offer(10.0), offer(20.0)],
            ..Default::default()
        };
        product.keep_cheapest_offers(2);
        assert_eq!(product.offers, [offer(10.0), offer(20.0)]);
    }
}
