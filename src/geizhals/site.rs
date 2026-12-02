use std::{convert::Infallible, str::FromStr};

#[derive(Debug, Clone, PartialEq)]
pub enum ShopLocation {
    Anywhere,
    /// A Geizhals location code such as `de`, `at`, `pl`, `uk` or `eu`.
    Region(String),
}

impl FromStr for ShopLocation {
    type Err = Infallible;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        Ok(match code {
            "all" => Self::Anywhere,
            region => Self::Region(region.to_string()),
        })
    }
}

#[derive(Debug, Clone)]
pub struct GeizhalsSite {
    base_url: String,
    shop_location: ShopLocation,
}

impl GeizhalsSite {
    pub fn new(domain: &str, shop_location: ShopLocation) -> Self {
        Self {
            base_url: format!("https://{domain}/"),
            shop_location,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn search_url(&self, query: &str) -> String {
        let encoded_query: String =
            url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        self.restricted_to_shop_location(&format!("{}?fs={encoded_query}", self.base_url))
    }

    pub fn restricted_to_shop_location(&self, url: &str) -> String {
        let ShopLocation::Region(region) = &self.shop_location else {
            return url.to_string();
        };
        if url.contains("hloc=") {
            return url.to_string();
        }
        let separator = if url.contains('?') { '&' } else { '?' };
        format!("{url}{separator}hloc={region}")
    }
}

/// Geizhals product pages look like `/some-name-a1234567.html`.
pub fn is_product_page_url(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let Some(stem) = path.strip_suffix(".html") else {
        return false;
    };
    let Some((_, article_id)) = stem.rsplit_once("-a") else {
        return false;
    };
    !article_id.is_empty() && article_id.chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german_site() -> GeizhalsSite {
        GeizhalsSite::new("geizhals.de", ShopLocation::Region("de".into()))
    }

    #[test]
    fn recognises_product_page_urls() {
        assert!(is_product_page_url(
            "/asus-prime-radeon-rx-9070-xt-a3430251.html"
        ));
        assert!(is_product_page_url("https://geizhals.de/x-a1.html?hloc=de"));
        assert!(!is_product_page_url("/?cat=gra16_512"));
        assert!(!is_product_page_url("/some-page.html"));
    }

    #[test]
    fn search_url_is_encoded_and_location_restricted() {
        assert_eq!(
            german_site().search_url("Samsung 990 Pro"),
            "https://geizhals.de/?fs=Samsung+990+Pro&hloc=de"
        );
    }

    #[test]
    fn existing_location_restriction_is_kept() {
        let url = "https://geizhals.de/x-a1.html?hloc=at";
        assert_eq!(german_site().restricted_to_shop_location(url), url);
    }

    #[test]
    fn anywhere_adds_no_restriction() {
        let site = GeizhalsSite::new("geizhals.de", "all".parse().unwrap());
        assert_eq!(
            site.restricted_to_shop_location("https://geizhals.de/x-a1.html"),
            "https://geizhals.de/x-a1.html"
        );
    }
}
