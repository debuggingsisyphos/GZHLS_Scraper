//! Pure HTML parsing for Geizhals pages. No network code here, so it can be
//! unit-tested against saved HTML.
//!
//! Geizhals changes its markup now and then, so every extractor tries the
//! known selectors first and falls back to looser heuristics.

use scraper::{ElementRef, Html, Selector};

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Offer {
    pub shop: String,
    pub price_eur: Option<f64>,
    pub shipping: String,
    pub availability: String,
    pub offer_url: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProductPage {
    pub name: String,
    pub offers: Vec<Offer>,
    /// Lowest price from JSON-LD, used when the offer list can't be parsed.
    pub low_price: Option<f64>,
    pub offer_count: Option<u32>,
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn text_of(el: ElementRef) -> String {
    el.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A Geizhals product page path looks like `/some-name-a1234567.html`.
pub fn is_product_path(href: &str) -> bool {
    let path = href.split(['?', '#']).next().unwrap_or("");
    let Some(stem) = path.strip_suffix(".html") else { return false };
    let Some(idx) = stem.rfind("-a") else { return false };
    let id = &stem[idx + 2..];
    !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
}

pub fn absolutize(base: &str, href: &str) -> String {
    match url::Url::parse(base).and_then(|b| b.join(href)) {
        Ok(u) => u.to_string(),
        Err(_) => href.to_string(),
    }
}

/// Parse a German price like "€ 1.082,00", "1.082,00 €" or "ab € 299,-".
pub fn parse_price(s: &str) -> Option<f64> {
    // Find the first run of digits/separators.
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let run: String = s[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == '-')
        .collect();
    let run = run.trim_end_matches(['-', '.', ',']).replace(",-", "");
    let normalized = run.replace('.', "").replace(',', ".");
    normalized.parse().ok()
}

/// Search results page: return product hits in page order.
pub fn parse_search(html: &str, base: &str) -> Vec<SearchHit> {
    let doc = Html::parse_document(html);
    let mut hits = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Known markup (2024+): .listview__item > a.listview__name-link
    for a in doc.select(&sel(".listview__name-link, .productlist__link, a.product-name")) {
        if let Some(href) = a.value().attr("href") {
            if is_product_path(href) && seen.insert(href.to_string()) {
                hits.push(SearchHit { name: text_of(a), url: absolutize(base, href) });
            }
        }
    }
    if !hits.is_empty() {
        return hits;
    }

    // Fallback: any link to a product page that has visible text.
    for a in doc.select(&sel("a[href]")) {
        let href = a.value().attr("href").unwrap_or("");
        let name = text_of(a);
        if is_product_path(href) && name.len() > 3 && seen.insert(href.to_string()) {
            hits.push(SearchHit { name, url: absolutize(base, href) });
        }
    }
    hits
}

fn first_text(scope: ElementRef, selectors: &str) -> String {
    scope.select(&sel(selectors)).map(text_of).find(|t| !t.is_empty()).unwrap_or_default()
}

fn shop_name(offer: ElementRef) -> String {
    let t = first_text(
        offer,
        ".merchant__logo-caption, .offer__merchant-name, .merchant__name, .merchant-name, \
         [class*=merchant] [class*=name]",
    );
    if !t.is_empty() {
        return t;
    }
    // Logo-only merchants: use the image alt/title.
    for img in offer.select(&sel("[class*=merchant] img, img[alt]")) {
        for attr in ["alt", "title"] {
            if let Some(v) = img.value().attr(attr) {
                let v = v.trim();
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
    }
    String::new()
}

fn offer_link(offer: ElementRef, base: &str) -> String {
    for a in offer.select(&sel("a[href]")) {
        let href = a.value().attr("href").unwrap_or("");
        if href.contains("/redir/") || href.contains("redir.") || href.contains("clickout") {
            return absolutize(base, href);
        }
    }
    String::new()
}

fn parse_offer(offer: ElementRef, base: &str) -> Option<Offer> {
    let price_text = first_text(offer, ".gh_price, .offer__price, [class*=price]");
    let price_eur = parse_price(&price_text);
    let shop = shop_name(offer);
    if price_eur.is_none() && shop.is_empty() {
        return None;
    }
    Some(Offer {
        shop,
        price_eur,
        shipping: first_text(offer, ".offer__shipping, [class*=shipping], [class*=versand]"),
        availability: first_text(
            offer,
            ".offer__delivery-time, .delivery-time, [class*=delivery], [class*=availability]",
        ),
        offer_url: offer_link(offer, base),
    })
}

/// Read lowPrice / offerCount / name from JSON-LD, if present.
fn parse_json_ld(doc: &Html, page: &mut ProductPage) {
    for s in doc.select(&sel(r#"script[type="application/ld+json"]"#)) {
        let raw = s.text().collect::<String>();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
        let items = match v {
            serde_json::Value::Array(a) => a,
            other => vec![other],
        };
        for item in items {
            if item.get("@type").and_then(|t| t.as_str()) != Some("Product") {
                continue;
            }
            if page.name.is_empty() {
                if let Some(n) = item.get("name").and_then(|n| n.as_str()) {
                    page.name = n.to_string();
                }
            }
            if let Some(o) = item.get("offers") {
                let num = |k: &str| {
                    o.get(k).and_then(|x| {
                        x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))
                    })
                };
                page.low_price = num("lowPrice").or_else(|| num("price"));
                page.offer_count = num("offerCount").map(|c| c as u32);
            }
        }
    }
}

pub fn parse_product(html: &str, base: &str) -> ProductPage {
    let doc = Html::parse_document(html);
    let mut page = ProductPage::default();

    if let Some(h1) = doc.select(&sel("h1")).next() {
        page.name = text_of(h1);
    }
    parse_json_ld(&doc, &mut page);

    // Known markup: offer rows inside #offer__list, each with class "offer".
    let row_selectors = [
        "#offer__list .offer",
        "#offer__list [id^=offer__]",
        ".offer__list .offer",
        "[id^=offer__][class*=offer]",
        ".offer",
    ];
    for rs in row_selectors {
        let offers: Vec<Offer> =
            doc.select(&sel(rs)).filter_map(|row| parse_offer(row, base)).collect();
        if offers.iter().any(|o| o.price_eur.is_some()) {
            page.offers = offers.into_iter().filter(|o| o.price_eur.is_some()).collect();
            break;
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://geizhals.de/?fs=test";

    #[test]
    fn prices() {
        assert_eq!(parse_price("€ 1.082,00"), Some(1082.0));
        assert_eq!(parse_price("1.082,00 €"), Some(1082.0));
        assert_eq!(parse_price("ab € 299,90"), Some(299.9));
        assert_eq!(parse_price("€ 299,-"), Some(299.0));
        assert_eq!(parse_price("—"), None);
    }

    #[test]
    fn product_paths() {
        assert!(is_product_path("/asus-prime-radeon-rx-9070-xt-a3430251.html"));
        assert!(is_product_path("https://geizhals.de/x-a1.html?hloc=de"));
        assert!(!is_product_path("/?cat=gra16_512"));
        assert!(!is_product_path("/some-page.html"));
    }

    #[test]
    fn search_known_markup() {
        let html = r#"<div class="listview__item">
            <a class="listview__name-link" href="/asus-rx-9070-xt-a3430251.html">ASUS Prime
               Radeon RX 9070 XT</a><span class="price">€ 649,00</span></div>
            <div class="listview__item"><a class="listview__name-link"
               href="/other-a99.html">Other</a></div>"#;
        let hits = parse_search(html, BASE);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].name, "ASUS Prime Radeon RX 9070 XT");
        assert_eq!(hits[0].url, "https://geizhals.de/asus-rx-9070-xt-a3430251.html");
    }

    #[test]
    fn search_fallback() {
        let html = r#"<a href="/?cat=x">Category</a>
            <a href="/samsung-990-pro-1tb-a2810713.html">Samsung 990 Pro 1TB</a>"#;
        let hits = parse_search(html, BASE);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Samsung 990 Pro 1TB");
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
        let p = parse_product(html, "https://geizhals.de/x-a1.html");
        assert_eq!(p.name, "Samsung SSD 990 PRO 1TB");
        assert_eq!(p.offers.len(), 2);
        assert_eq!(p.offers[0].shop, "Mindfactory");
        assert_eq!(p.offers[0].price_eur, Some(99.9));
        assert_eq!(p.offers[0].availability, "Lagernd");
        assert_eq!(p.offers[0].offer_url, "https://geizhals.de/redir/123");
        assert_eq!(p.offers[1].shop, "Alternate");
    }

    #[test]
    fn json_ld_fallback() {
        let html = r#"<script type="application/ld+json">
          {"@type":"Product","name":"Thing","offers":{"@type":"AggregateOffer",
           "lowPrice":"89.99","offerCount":12}}</script>"#;
        let p = parse_product(html, BASE);
        assert!(p.offers.is_empty());
        assert_eq!(p.name, "Thing");
        assert_eq!(p.low_price, Some(89.99));
        assert_eq!(p.offer_count, Some(12));
    }
}
