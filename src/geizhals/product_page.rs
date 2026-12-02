use scraper::{ElementRef, Html};
use serde_json::Value;

use super::html::{absolute_url, first_non_empty_text, normalized_text, selector};
use crate::domain::{EuroPrice, Offer, Product};

/// Tried in order; the first that yields priced offers wins. Geizhals changes its markup now and
/// then, so the list runs from the known markup to looser guesses.
const OFFER_ROW_CANDIDATES: [&str; 5] = [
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
const STRUCTURED_DATA: &str = r#"script[type="application/ld+json"]"#;

pub fn parse_product_page(html: &str, product_url: &str) -> Product {
    let document = Html::parse_document(html);
    let structured_data = structured_product_data(&document);

    let heading = document.select(&selector("h1")).next().map(normalized_text);
    let name = heading
        .filter(|name| !name.is_empty())
        .or(structured_data.name)
        .unwrap_or_default();

    Product {
        name,
        url: product_url.to_string(),
        offers: priced_offers(&document, product_url),
        advertised_lowest_price: structured_data.lowest_price,
    }
}

fn priced_offers(document: &Html, product_url: &str) -> Vec<Offer> {
    OFFER_ROW_CANDIDATES
        .iter()
        .map(|row_css| {
            document
                .select(&selector(row_css))
                .filter_map(|row| priced_offer(row, product_url))
                .collect()
        })
        .find(|offers: &Vec<Offer>| !offers.is_empty())
        .unwrap_or_default()
}

fn priced_offer(row: ElementRef, product_url: &str) -> Option<Offer> {
    let price = EuroPrice::parse_german_notation(&first_non_empty_text(row, PRICE))?;
    Some(Offer {
        shop: shop_name(row),
        price,
        shipping: first_non_empty_text(row, SHIPPING),
        availability: first_non_empty_text(row, AVAILABILITY),
        offer_url: shop_redirect_url(row, product_url),
    })
}

/// Some merchants are shown only as a logo, so their name comes from the image's alt or title.
fn shop_name(row: ElementRef) -> String {
    let caption = first_non_empty_text(row, SHOP_NAME);
    if !caption.is_empty() {
        return caption;
    }
    row.select(&selector(SHOP_LOGO))
        .flat_map(|logo| [logo.value().attr("alt"), logo.value().attr("title")])
        .flatten()
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn shop_redirect_url(row: ElementRef, product_url: &str) -> String {
    let is_redirect = |href: &&str| {
        ["/redir/", "redir.", "clickout"]
            .iter()
            .any(|marker| href.contains(marker))
    };
    row.select(&selector("a[href]"))
        .filter_map(|link| link.value().attr("href"))
        .find(is_redirect)
        .map(|href| absolute_url(product_url, href))
        .unwrap_or_default()
}

#[derive(Default)]
struct StructuredProductData {
    name: Option<String>,
    lowest_price: Option<EuroPrice>,
}

/// Reads the schema.org `Product` that Geizhals embeds as JSON-LD for search engines.
fn structured_product_data(document: &Html) -> StructuredProductData {
    let mut data = StructuredProductData::default();
    let script_selector = selector(STRUCTURED_DATA);
    let json_documents = document.select(&script_selector).filter_map(|script| {
        serde_json::from_str::<Value>(&script.text().collect::<String>()).ok()
    });

    for json in json_documents {
        let items = match json {
            Value::Array(items) => items,
            single_item => vec![single_item],
        };
        for product in items.iter().filter(|item| item["@type"] == "Product") {
            data.name = data
                .name
                .or_else(|| product["name"].as_str().map(str::to_string));
            if let Some(offers) = product.get("offers") {
                data.lowest_price = number(&offers["lowPrice"])
                    .or_else(|| number(&offers["price"]))
                    .map(EuroPrice::from_euros);
            }
        }
    }
    data
}

/// schema.org allows numbers as JSON numbers or as strings.
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_offers_from_known_markup() {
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
        let product = parse_product_page(html, "https://geizhals.de/x-a1.html");
        assert_eq!(product.name, "Samsung SSD 990 PRO 1TB");
        assert_eq!(product.url, "https://geizhals.de/x-a1.html");
        assert_eq!(product.offers.len(), 2);
        assert_eq!(product.offers[0].shop, "Mindfactory");
        assert_eq!(product.offers[0].price, EuroPrice::from_euros(99.9));
        assert_eq!(product.offers[0].availability, "Lagernd");
        assert_eq!(product.offers[0].shipping, "€ 6,99 Versand");
        assert_eq!(product.offers[0].offer_url, "https://geizhals.de/redir/123");
        assert_eq!(product.offers[1].shop, "Alternate");
    }

    #[test]
    fn falls_back_to_structured_data_without_offer_list() {
        let html = r#"<script type="application/ld+json">
          {"@type":"Product","name":"Thing","offers":{"@type":"AggregateOffer",
           "lowPrice":"89.99","offerCount":12}}</script>"#;
        let product = parse_product_page(html, "https://geizhals.de/thing-a1.html");
        assert!(product.offers.is_empty());
        assert_eq!(product.name, "Thing");
        assert_eq!(
            product.advertised_lowest_price,
            Some(EuroPrice::from_euros(89.99))
        );
    }

    #[test]
    fn ignores_offer_rows_without_price() {
        let html = r#"<div id="offer__list">
            <div class="offer"><span class="merchant__name">No price shop</span></div>
            <div class="offer"><span class="gh_price">€ 5,00</span></div></div>"#;
        let product = parse_product_page(html, "https://geizhals.de/x-a1.html");
        assert_eq!(product.offers.len(), 1);
        assert_eq!(product.offers[0].price, EuroPrice::from_euros(5.0));
    }
}
