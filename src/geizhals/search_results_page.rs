use std::collections::HashSet;

use scraper::{ElementRef, Html};

use super::html::{absolute_url, normalized_text, selector};
use super::site::is_product_page_url;

#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    pub name: String,
    pub url: String,
}

const KNOWN_RESULT_LINKS: &str = ".listview__name-link, .productlist__link, a.product-name";
const MIN_PLAUSIBLE_NAME_LENGTH: usize = 4;

/// Results in page order. Falls back to any named product link when the known markup is missing,
/// because Geizhals changes its markup now and then.
pub fn parse_search_results(html: &str, base_url: &str) -> Vec<SearchResult> {
    let document = Html::parse_document(html);

    let known_results = product_links(&document, KNOWN_RESULT_LINKS, base_url, |_| true);
    if !known_results.is_empty() {
        return known_results;
    }
    product_links(&document, "a[href]", base_url, |name| {
        name.len() >= MIN_PLAUSIBLE_NAME_LENGTH
    })
}

fn product_links(
    document: &Html,
    css: &str,
    base_url: &str,
    is_plausible_name: impl Fn(&str) -> bool,
) -> Vec<SearchResult> {
    let mut seen_hrefs = HashSet::new();
    document
        .select(&selector(css))
        .filter_map(|link| search_result(link, base_url))
        .filter(|(href, result)| is_plausible_name(&result.name) && seen_hrefs.insert(href.clone()))
        .map(|(_, result)| result)
        .collect()
}

fn search_result(link: ElementRef, base_url: &str) -> Option<(String, SearchResult)> {
    let href = link.value().attr("href")?;
    is_product_page_url(href).then(|| {
        let result = SearchResult {
            name: normalized_text(link),
            url: absolute_url(base_url, href),
        };
        (href.to_string(), result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_URL: &str = "https://geizhals.de/?fs=test";

    #[test]
    fn reads_known_result_markup() {
        let html = r#"<div class="listview__item">
            <a class="listview__name-link" href="/asus-rx-9070-xt-a3430251.html">ASUS Prime
               Radeon RX 9070 XT</a><span class="price">€ 649,00</span></div>
            <div class="listview__item"><a class="listview__name-link"
               href="/other-a99.html">Other</a></div>"#;
        let results = parse_search_results(html, BASE_URL);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "ASUS Prime Radeon RX 9070 XT");
        assert_eq!(
            results[0].url,
            "https://geizhals.de/asus-rx-9070-xt-a3430251.html"
        );
    }

    #[test]
    fn falls_back_to_any_named_product_link() {
        let html = r#"<a href="/?cat=x">Category</a>
            <a href="/samsung-990-pro-1tb-a2810713.html">Samsung 990 Pro 1TB</a>"#;
        let results = parse_search_results(html, BASE_URL);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "Samsung 990 Pro 1TB");
    }

    #[test]
    fn lists_each_product_once() {
        let html = r#"<a class="listview__name-link" href="/a-a1.html">A</a>
            <a class="listview__name-link" href="/a-a1.html">A again</a>"#;
        assert_eq!(parse_search_results(html, BASE_URL).len(), 1);
    }
}
