#[derive(Debug, Clone, PartialEq)]
pub enum ProductRequest {
    /// A product name, EAN or manufacturer part number to search for.
    Search(String),
    /// A Geizhals product page, which needs no search.
    ProductPage(String),
}

impl ProductRequest {
    /// A given product page wins over a search query, because it cannot match the wrong product.
    pub fn from_query_and_url(query: &str, url: &str) -> Option<Self> {
        let (query, url) = (query.trim(), url.trim());
        if !url.is_empty() {
            Some(Self::ProductPage(url.to_string()))
        } else if !query.is_empty() {
            Some(Self::Search(query.to_string()))
        } else {
            None
        }
    }

    pub fn as_input_text(&self) -> &str {
        match self {
            Self::Search(query) => query,
            Self::ProductPage(url) => url,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_page_takes_precedence_over_query() {
        assert_eq!(
            ProductRequest::from_query_and_url(
                "Samsung 990 Pro",
                " https://geizhals.de/x-a1.html "
            ),
            Some(ProductRequest::ProductPage(
                "https://geizhals.de/x-a1.html".into()
            ))
        );
    }

    #[test]
    fn query_alone_becomes_search() {
        assert_eq!(
            ProductRequest::from_query_and_url(" 8806094215014 ", ""),
            Some(ProductRequest::Search("8806094215014".into()))
        );
    }

    #[test]
    fn blank_row_is_no_request() {
        assert_eq!(ProductRequest::from_query_and_url("  ", ""), None);
    }
}
