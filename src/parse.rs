//! Reads Geizhals pages. No network code, so it can be tested against saved HTML.

use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

use crate::domain::{Offer, Product};

// Geizhals changes its markup now and then. Each selector lists the known markup first and
// looser guesses after it; when parsing breaks, adjust these against pages saved with --debug-dir.
const SEARCH_RESULT_LINK: &str = ".listview__name-link, .productlist__link, a.product-name";
const OFFER_ROWS: [&str; 5] = [
    "#offer__list .offer",
    "#offer__list [id^=offer__]",
    ".offer__list .offer",
    "[id^=offer__][class*=offer]",
    ".offer",
];
const PRICE: &str = ".gh_price, .offer__price, [class*=price]";
const SHOP_NAME: &str = ".merchant__logo-caption, .offer__merchant-name, .merchant__name, \
                         .merchant-name, [class*=merchant] [class*=name]";
const SHOP_LOGO: &str = "[class*=merchant] img, img[alt]";
const SHIPPING: &str = ".offer__shipping, [class*=shipping], [class*=versand]";
const AVAILABILITY: &str =
    ".offer__delivery-time, .delivery-time, [class*=delivery], [class*=availability]";
const SHOP_REDIRECT_MARKERS: [&str; 3] = ["/redir/", "redir.", "clickout"];
const JSON_LD: &str = r#"script[type="application/ld+json"]"#;

pub struct SearchResult {
    pub name: String,
    pub url: String,
}

/// Geizhals product pages look like `/some-name-a1234567.html`.
pub fn is_product_page(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    path.strip_suffix(".html")
        .and_then(|stem| stem.rsplit_once("-a"))
        .is_some_and(|(_, id)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

/// Falls back to any named product link when the known result markup is missing.
pub fn top_search_result(html: &str, base_url: &str) -> Option<SearchResult> {
    let document = Html::parse_document(html);
    let (result_links, any_links) = (selector(SEARCH_RESULT_LINK), selector("a[href]"));
    let to_result = |link: ElementRef| {
        let href = link.value().attr("href")?;
        let name = text(link);
        is_product_page(href).then(|| SearchResult {
            name,
            url: absolute_url(base_url, href),
        })
    };
    let known_result = document.select(&result_links).find_map(to_result);
    known_result.or_else(|| {
        let mut named_links = document.select(&any_links).filter_map(to_result);
        named_links.find(|result| result.name.len() > 3)
    })
}

pub fn product_page(html: &str, product_url: &str) -> Product {
    let document = Html::parse_document(html);
    let json_ld = json_ld_product(&document);
    let mut name = first_text(document.root_element(), "h1");
    if name.is_empty() {
        name = json_ld["name"].as_str().unwrap_or_default().to_string();
    }
    let advertised_price = |key| number(&json_ld["offers"][key]);
    Product {
        name,
        url: product_url.to_string(),
        offers: offers(&document, product_url),
        lowest_price_eur: advertised_price("lowPrice").or_else(|| advertised_price("price")),
    }
}

/// Offers from the first row selector that yields any.
fn offers(document: &Html, product_url: &str) -> Vec<Offer> {
    OFFER_ROWS
        .iter()
        .map(|rows| {
            let rows = selector(rows);
            document
                .select(&rows)
                .filter_map(|row| offer(row, product_url))
                .collect()
        })
        .find(|offers: &Vec<Offer>| !offers.is_empty())
        .unwrap_or_default()
}

/// Rows without a readable price are not offers.
fn offer(row: ElementRef, product_url: &str) -> Option<Offer> {
    Some(Offer {
        price_eur: parse_price(&first_text(row, PRICE))?,
        shop: shop_name(row),
        shipping: first_text(row, SHIPPING),
        availability: first_text(row, AVAILABILITY),
        offer_url: shop_redirect_url(row, product_url),
    })
}

/// Some shops show only a logo, so its alt or title text is the name.
fn shop_name(row: ElementRef) -> String {
    let caption = first_text(row, SHOP_NAME);
    if !caption.is_empty() {
        return caption;
    }
    let logos = selector(SHOP_LOGO);
    row.select(&logos)
        .flat_map(|logo| [logo.value().attr("alt"), logo.value().attr("title")])
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn shop_redirect_url(row: ElementRef, product_url: &str) -> String {
    let links = selector("a[href]");
    row.select(&links)
        .filter_map(|link| link.value().attr("href"))
        .find(|href| {
            SHOP_REDIRECT_MARKERS
                .iter()
                .any(|marker| href.contains(marker))
        })
        .map(|href| absolute_url(product_url, href))
        .unwrap_or_default()
}

/// The schema.org product Geizhals embeds for search engines, or `Null`.
fn json_ld_product(document: &Html) -> Value {
    let scripts = selector(JSON_LD);
    document
        .select(&scripts)
        .filter_map(|script| serde_json::from_str(&script.text().collect::<String>()).ok())
        .flat_map(|json| match json {
            Value::Array(items) => items,
            item => vec![item],
        })
        .find(|item| item["@type"] == "Product")
        .unwrap_or_default()
}

/// schema.org numbers may be JSON numbers or strings.
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

/// German notation: "€ 1.082,00", "1.082,00 €" or "ab € 299,-".
fn parse_price(text: &str) -> Option<f64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let is_amount = |c: &char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-');
    let amount: String = text[start..].chars().take_while(is_amount).collect();
    let amount = amount.trim_end_matches(['-', '.', ',']);
    amount.replace('.', "").replace(',', ".").parse().ok()
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid CSS selector")
}

/// The element's text with whitespace collapsed.
fn text(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_text(scope: ElementRef, css: &str) -> String {
    let matches = selector(css);
    scope
        .select(&matches)
        .map(text)
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

fn absolute_url(base: &str, href: &str) -> String {
    match url::Url::parse(base).and_then(|base| base.join(href)) {
        Ok(url) => url.to_string(),
        Err(_) => href.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_URL: &str = "https://geizhals.de/?fs=test";

    #[test]
    fn prices() {
        assert_eq!(parse_price("€ 1.082,00"), Some(1082.0));
        assert_eq!(parse_price("1.082,00 €"), Some(1082.0));
        assert_eq!(parse_price("ab € 299,90"), Some(299.9));
        assert_eq!(parse_price("€ 299,-"), Some(299.0));
        assert_eq!(parse_price("—"), None);
    }

    #[test]
    fn product_pages() {
        assert!(is_product_page(
            "/asus-prime-radeon-rx-9070-xt-a3430251.html"
        ));
        assert!(is_product_page("https://geizhals.de/x-a1.html?hloc=de"));
        assert!(!is_product_page("/?cat=gra16_512"));
        assert!(!is_product_page("/some-page.html"));
    }

    #[test]
    fn search_known_markup() {
        let html = r#"<a href="/decoy-a7.html">Decoy link</a>
            <div class="listview__item"><a class="listview__name-link" href="/asus-rx-9070-xt-a3430251.html">ASUS Prime
               Radeon RX 9070 XT</a><span class="price">€ 649,00</span></div>"#;
        let result = top_search_result(html, BASE_URL).unwrap();
        assert_eq!(result.name, "ASUS Prime Radeon RX 9070 XT");
        assert_eq!(
            result.url,
            "https://geizhals.de/asus-rx-9070-xt-a3430251.html"
        );
    }

    #[test]
    fn search_fallback() {
        let html = r#"<a href="/?cat=x">Category</a> <a href="/x-a5.html">X</a>
            <a href="/samsung-990-pro-1tb-a2810713.html">Samsung 990 Pro 1TB</a>"#;
        assert_eq!(
            top_search_result(html, BASE_URL).unwrap().name,
            "Samsung 990 Pro 1TB"
        );
    }

    #[test]
    fn product_offers() {
        let html = r#"<h1>Samsung SSD 990 PRO 1TB</h1>
          <div id="offer__list">
            <div class="row offer" id="offer__1">
              <div class="offer__price"><span class="gh_price">€ 99,90</span></div>
              <div class="merchant"><span class="merchant__logo-caption">Mindfactory</span></div>
              <div class="offer__delivery-time">Lagernd</div>
              <div class="offer__shipping">€ 6,99 Versand</div>
              <a href="/redir/123">Zum Shop</a>
            </div>
            <div class="row offer" id="offer__2">
              <span class="gh_price">€ 104,49</span>
              <div class="merchant"><img alt="Alternate" src="x.png"></div>
              <a href="https://geizhals.de/redir/456">Zum Shop</a>
            </div>
          </div>"#;
        let product = product_page(html, "https://geizhals.de/x-a1.html");
        assert_eq!(product.name, "Samsung SSD 990 PRO 1TB");
        assert_eq!(product.offers.len(), 2);
        let first = &product.offers[0];
        assert_eq!(
            (first.shop.as_str(), first.price_eur),
            ("Mindfactory", 99.9)
        );
        assert_eq!(
            (first.availability.as_str(), first.shipping.as_str()),
            ("Lagernd", "€ 6,99 Versand")
        );
        assert_eq!(first.offer_url, "https://geizhals.de/redir/123");
        assert_eq!(product.offers[1].shop, "Alternate");
    }

    #[test]
    fn json_ld_fallback() {
        let html = r#"<script type="application/ld+json">
          {"@type":"Product","name":"Thing","offers":{"@type":"AggregateOffer",
           "lowPrice":"89.99","offerCount":12}}</script>"#;
        let product = product_page(html, BASE_URL);
        assert!(product.offers.is_empty());
        assert_eq!(product.name, "Thing");
        assert_eq!(product.lowest_price_eur, Some(89.99));
    }
}
