use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EuroPrice(f64);

impl EuroPrice {
    pub fn from_euros(euros: f64) -> Self {
        Self(euros)
    }

    pub fn as_euros(self) -> f64 {
        self.0
    }

    /// Accepts German notation as shown on Geizhals: "€ 1.082,00", "1.082,00 €", "ab € 299,-".
    pub fn parse_german_notation(text: &str) -> Option<Self> {
        let amount_start = text.find(|c: char| c.is_ascii_digit())?;
        let amount: String = text[amount_start..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
            .collect();
        let without_trailing_dash = amount.trim_end_matches(['-', '.', ',']);
        let decimal_notation = without_trailing_dash.replace('.', "").replace(',', ".");
        decimal_notation.parse().ok().map(Self)
    }

    pub fn cheapest_first(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Option<f64> {
        EuroPrice::parse_german_notation(text).map(EuroPrice::as_euros)
    }

    #[test]
    fn parses_german_price_notations() {
        assert_eq!(parsed("€ 1.082,00"), Some(1082.0));
        assert_eq!(parsed("1.082,00 €"), Some(1082.0));
        assert_eq!(parsed("ab € 299,90"), Some(299.9));
        assert_eq!(parsed("€ 299,-"), Some(299.0));
    }

    #[test]
    fn rejects_text_without_amount() {
        assert_eq!(parsed("—"), None);
    }
}
