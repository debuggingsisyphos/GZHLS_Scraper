use scraper::{ElementRef, Selector};

pub fn selector(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|error| panic!("invalid CSS selector `{css}`: {error}"))
}

pub fn normalized_text(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn first_non_empty_text(scope: ElementRef, css: &str) -> String {
    scope
        .select(&selector(css))
        .map(normalized_text)
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

pub fn absolute_url(base: &str, href: &str) -> String {
    match url::Url::parse(base).and_then(|base| base.join(href)) {
        Ok(url) => url.to_string(),
        Err(_) => href.to_string(),
    }
}
