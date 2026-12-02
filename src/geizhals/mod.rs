//! Everything specific to geizhals.de and its sister sites.
//!
//! Page parsing has no network code, so it can be unit-tested against saved HTML.

mod html;
mod polite_client;
mod product_page;
mod search_results_page;
mod site;

pub use polite_client::{PageArchive, PoliteClient};
pub use product_page::parse_product_page;
pub use search_results_page::parse_search_results;
pub use site::{GeizhalsSite, ShopLocation, is_product_page_url};
