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
cp example.csv products.csv        # then put your products in it
geizhals-csv check products.csv    # optional: find bad rows without making any requests
geizhals-csv scrape products.csv   # writes prices.csv
```

### The product list

Start from [`example.csv`](example.csv). It needs a header row with a `url` column of Geizhals product pages (they end in `-a<number>.html`). A `name` column is optional and only used as your label. Any other columns are left alone.

```csv
name,url
ASUS Prime Radeon RX 9070 XT OC,https://geizhals.de/asus-prime-radeon-rx-9070-xt-oc-a3430251.html
```

Before the first request, the list is checked. Rows with no URL, a non-Geizhals link or a link that isn't a product page are reported with their line number and skipped. So is a second row for the same product.

The tool doesn't search Geizhals by name or EAN: the search is behind a Cloudflare browser check that a script can't pass, while product pages load fine.

### Long lists

- **Resume.** Prices are saved as they come in. If a run stops (Ctrl-C, a dropped connection, or Geizhals refusing requests), run it again with `--resume`. Products already done are skipped, and failed ones are tried again. Without `--resume` or `--fresh`, an existing output file is never overwritten.
- **Progress.** Each product shows `[1243/5000] 24%, about 2h 05m left`, and the run ends with a count per status.
- **Moved products.** When Geizhals redirects a URL to a renamed page, the prices are read from the new page and `products.updated.csv` is written: your list with the new URLs, everything else unchanged. Use it in place of the old list.
- **Fixing broken rows.** Products that are gone or failed, plus unusable rows, go to `needs_fixing.csv`, with their line, problem and a Geizhals search link. Open the link, copy the right product page into the `new_url` column, then run

  ```sh
  geizhals-csv apply-fixes needs_fixing.csv products.csv
  geizhals-csv scrape products.csv --resume
  ```

  `apply-fixes` copies the new URLs into your list (the old version is kept as `products.csv.bak`). It skips rows whose URL you changed in the meantime and new URLs that aren't product pages. The resumed scrape then looks up only the fixed rows.

### Output

| column | meaning |
|---|---|
| `name` | your name for the product |
| `input_url` | the URL from your list |
| `product_name` | product as named on Geizhals |
| `moved_to` | empty, unless Geizhals redirected `input_url` to a renamed product page: then that page, where the offers were read from |
| `shop` | merchant |
| `price_eur` | price in EUR |
| `shipping` | shipping info as shown |
| `availability` | stock / delivery time as shown |
| `offer_url` | Geizhals redirect link to the shop |
| `status` | `ok`, `lowest_price_only`, `no_offers`, `gone` or `error: …` |
| `scraped_at` | local timestamp |

There's one row per offer, cheapest first, or a single status row when a product has no offers.

### Options of `scrape`

| flag | default | |
|---|---|---|
| `-o, --output` | `prices.csv` | price report |
| `--fixes` | `needs_fixing.csv` | list of rows that need a new URL |
| `--resume` | | continue the run in the output file |
| `--fresh` | | overwrite the output file |
| `--hloc` | `de` | shop location filter (`de`, `at`, `eu`, …, or `all`) |
| `--delay` | `2.0` | seconds between requests, plus 0–1 s random jitter |
| `--max-offers` | `0` | keep only the N cheapest offers per product (0 = all) |
| `--debug-dir` | none | save every fetched HTML page here |

At the default delay, a list of 1,000 products takes about 40 minutes.

## When it breaks

Geizhals changes its HTML from time to time. If you get `no_offers` or `lowest_price_only`, run the tool again with `--debug-dir debug/` and adjust the selectors at the top of `src/parse.rs` to match the saved pages. Parsing is kept separate from the network code and has unit tests (`cargo test`), so you can fix it against a saved page without making any requests.

`cargo test -- --ignored` runs live tests that look up a long-listed product on geizhals.de and check that its name, offers, prices and shop links still parse. CI runs them every Monday and on demand (Actions → CI → Run workflow), together with `cargo audit`; every push runs `cargo fmt --check`, `cargo clippy` and `cargo test`.

## Code layout

| file | responsibility |
|---|---|
| `domain.rs` | product requests, URL checks, products, offers and the outcome of a lookup |
| `geizhals.rs` | turns a request into an outcome: load the page, notice moved or gone products |
| `parse.rs` | reads Geizhals' HTML (selectors at the top) |
| `polite_client.rs` | HTTP client: Chrome fingerprint, delays, backoff when blocked |
| `input_file.rs` | the product list: read it, write it back with new URLs |
| `price_report.rs` | the output CSV, including resuming it |
| `fix_list.rs` | `needs_fixing.csv`: write it, read the filled-in URLs |
| `progress.rs` | the progress line and time estimate |
| `main.rs` | subcommands and the main loop |

## License

MIT
