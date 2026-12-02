use super::Product;

#[derive(Debug, Clone, PartialEq)]
pub enum LookupOutcome {
    Offers(Product),
    /// The offer list could not be read, but the advertised lowest price could.
    LowestPriceOnly(Product),
    NoOffersParsed(Product),
    NotFound,
    Failed {
        product_url: Option<String>,
        reason: String,
    },
}

impl LookupOutcome {
    pub fn from_product(product: Product) -> Self {
        if !product.offers.is_empty() {
            Self::Offers(product)
        } else if product.advertised_lowest_price.is_some() {
            Self::LowestPriceOnly(product)
        } else {
            Self::NoOffersParsed(product)
        }
    }

    pub fn status(&self) -> String {
        match self {
            Self::Offers(_) => "ok".into(),
            Self::LowestPriceOnly(_) => "lowest_price_only".into(),
            Self::NoOffersParsed(_) => "no_offers_parsed".into(),
            Self::NotFound => "not_found".into(),
            Self::Failed { reason, .. } => format!("error: {reason}"),
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::Offers(product) => format!("{} offers", product.offers.len()),
            _ => self.status(),
        }
    }
}
