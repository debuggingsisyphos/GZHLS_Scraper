use super::EuroPrice;

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub shop: String,
    pub price: EuroPrice,
    pub shipping: String,
    pub availability: String,
    pub offer_url: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Product {
    pub name: String,
    pub url: String,
    pub offers: Vec<Offer>,
    /// Lowest price Geizhals advertises for the product, independent of the parsed offer list.
    pub advertised_lowest_price: Option<EuroPrice>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OfferLimit {
    All,
    Cheapest(usize),
}

impl OfferLimit {
    pub fn from_max_offers(max_offers: usize) -> Self {
        match max_offers {
            0 => Self::All,
            count => Self::Cheapest(count),
        }
    }
}

impl Product {
    pub fn keep_cheapest_offers(&mut self, limit: OfferLimit) {
        self.offers.sort_by(|a, b| a.price.cheapest_first(&b.price));
        if let OfferLimit::Cheapest(count) = limit {
            self.offers.truncate(count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer_at(euros: f64) -> Offer {
        Offer {
            shop: format!("shop {euros}"),
            price: EuroPrice::from_euros(euros),
            shipping: String::new(),
            availability: String::new(),
            offer_url: String::new(),
        }
    }

    fn product_with_offers_at(prices: &[f64]) -> Product {
        Product {
            offers: prices.iter().copied().map(offer_at).collect(),
            ..Product::default()
        }
    }

    fn offer_prices(product: &Product) -> Vec<f64> {
        product
            .offers
            .iter()
            .map(|offer| offer.price.as_euros())
            .collect()
    }

    #[test]
    fn sorts_offers_cheapest_first() {
        let mut product = product_with_offers_at(&[30.0, 10.0, 20.0]);
        product.keep_cheapest_offers(OfferLimit::All);
        assert_eq!(offer_prices(&product), [10.0, 20.0, 30.0]);
    }

    #[test]
    fn limits_to_the_cheapest_offers() {
        let mut product = product_with_offers_at(&[30.0, 10.0, 20.0]);
        product.keep_cheapest_offers(OfferLimit::from_max_offers(2));
        assert_eq!(offer_prices(&product), [10.0, 20.0]);
    }

    #[test]
    fn zero_max_offers_means_all() {
        assert_eq!(OfferLimit::from_max_offers(0), OfferLimit::All);
    }
}
