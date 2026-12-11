# GZHLS_Scraper

Look up German hardware prices on [Geizhals](https://geizhals.de): give it a CSV of products, get back a CSV with every shop offer (shop, price, shipping, availability, link).

Unofficial tool, not affiliated with Geizhals / Preisvergleich Internet Services AG. For personal use only: keep the request rate low, and don't republish the scraped data.

## Build

```sh
cargo build --release
```

The binary ends up at `target/release/geizhals-csv`. Building needs `cmake`, `clang` and `perl`, because the HTTP client ([wreq](https://github.com/0x676e67/wreq)) compiles BoringSSL so it can present a real Chrome TLS fingerprint.

## Usage

```sh
cp example.csv products.csv   # then edit products.csv
geizhals-csv products.csv -o prices.csv
```

Start from [`example.csv`](example.csv): copy it and replace the rows with your products. It needs a header row with a `query` column, a `url` column, or both, and shows the three ways to name a product (by name, by EAN, by product page with a label):

```csv
query,url
Samsung 990 Pro 1TB,
8806094215014,
ASUS Prime Radeon RX 9070 XT OC,https://geizhals.de/asus-prime-radeon-rx-9070-xt-oc-a3430251.html
```

- **`query`**: a product name, EAN or manufacturer part number. The first search result is used and printed as `matched: …` so you can check it. EANs and part numbers match much more reliably than names.
- **`url`**: a Geizhals product page. This skips the search entirely, so it's the safest option. A `query` on the same row is then only your label for the product.

### Output

| column | meaning |
|---|---|
| `input` | the query from your file, or the URL if the row has no query |
| `product_name` | product as named on Geizhals |
| `product_url` | the Geizhals product page the offers were read from: the search match, or your URL after any redirect |
| `shop` | merchant |
| `price_eur` | price in EUR |
| `shipping` | shipping info as shown |
| `availability` | stock / delivery time as shown |
| `offer_url` | Geizhals redirect link to the shop |
| `status` | `ok`, `lowest_price_only`, `no_offers_parsed`, `not_found` or `error: …` |
| `scraped_at` | local timestamp |

There's one row per offer, sorted cheapest first. Results are written as they come in, so stopping the program partway through keeps everything scraped so far.

### Options

| flag | default | |
|---|---|---|
| `-o, --output` | `prices.csv` | output file |
| `--domain` | `geizhals.de` | or `geizhals.at`, `geizhals.eu` |
| `--hloc` | `de` | shop location filter (`de`, `at`, `eu`, …, or `all`) |
| `--delay` | `2.0` | seconds between requests, plus 0–1 s random jitter |
| `--max-offers` | `0` | keep only the N cheapest offers per product (0 = all) |
| `--debug-dir` | none | save every fetched HTML page here |

## When it breaks

Geizhals changes its HTML from time to time. If you get `no_offers_parsed` or `lowest_price_only`, run the tool again with `--debug-dir debug/` and adjust the selectors at the top of `src/parse.rs` to match the saved pages. Parsing is kept separate from the network code and has unit tests (`cargo test`), so you can fix it against a saved page without making any requests.

`cargo test -- --ignored` runs live tests that look up a long-listed product on geizhals.de and check that its name, offers, prices and shop links still parse. CI runs them every Monday and on demand (Actions → CI → Run workflow), together with `cargo audit`; every push runs `cargo fmt --check`, `cargo clippy` and `cargo test`.

## Code layout

| file | responsibility |
|---|---|
| `domain.rs` | product requests, products, offers and the outcome of a lookup |
| `geizhals.rs` | turns a request into an outcome: search, then read the offers |
| `parse.rs` | reads Geizhals' HTML (selectors at the top) |
| `polite_client.rs` | HTTP client: Chrome fingerprint, delays, backoff when blocked |
| `csv_files.rs` | reads the input CSV and writes the price report |
| `main.rs` | command-line arguments and the main loop |

## License

MIT
