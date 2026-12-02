use std::{fs::File, io::Read, path::Path};

use anyhow::{Context, Result, bail};

use crate::domain::ProductRequest;

/// The user's CSV: a header row with a `query` column, a `url` column, or both.
pub struct ProductRequestFile<R: Read> {
    reader: csv::Reader<R>,
    query_column: Option<usize>,
    url_column: Option<usize>,
}

pub struct NumberedRequest {
    /// 1-based data row, counting blank rows too, so it matches what the user sees in the file.
    pub row_number: usize,
    pub request: ProductRequest,
}

impl ProductRequestFile<File> {
    pub fn open(path: &Path) -> Result<Self> {
        let reader = csv::Reader::from_path(path)
            .with_context(|| format!("can't open {}", path.display()))?;
        Self::from_reader(reader)
    }
}

impl<R: Read> ProductRequestFile<R> {
    fn from_reader(mut reader: csv::Reader<R>) -> Result<Self> {
        let headers = reader.headers()?;
        let column = |name: &str| {
            headers
                .iter()
                .position(|header| header.trim().eq_ignore_ascii_case(name))
        };
        let (query_column, url_column) = (column("query"), column("url"));
        if query_column.is_none() && url_column.is_none() {
            bail!("input CSV needs a header row with a `query` and/or `url` column");
        }
        Ok(Self {
            reader,
            query_column,
            url_column,
        })
    }

    /// Blank rows are skipped.
    pub fn requests(self) -> impl Iterator<Item = Result<NumberedRequest>> {
        let Self {
            reader,
            query_column,
            url_column,
        } = self;
        reader
            .into_records()
            .enumerate()
            .filter_map(move |(index, record)| {
                let record = match record {
                    Ok(record) => record,
                    Err(error) => return Some(Err(error.into())),
                };
                let cell = |column: Option<usize>| {
                    column
                        .and_then(|column| record.get(column))
                        .unwrap_or_default()
                };
                let request =
                    ProductRequest::from_query_and_url(cell(query_column), cell(url_column))?;
                Some(Ok(NumberedRequest {
                    row_number: index + 1,
                    request,
                }))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requests_in(csv_text: &str) -> Result<Vec<(usize, ProductRequest)>> {
        let file = ProductRequestFile::from_reader(csv::Reader::from_reader(csv_text.as_bytes()))?;
        file.requests()
            .map(|numbered| numbered.map(|n| (n.row_number, n.request)))
            .collect()
    }

    #[test]
    fn reads_queries_and_urls_skipping_blank_rows() {
        let requests =
            requests_in("Query,URL\nSamsung 990 Pro,\n,\n,https://geizhals.de/x-a1.html\n")
                .unwrap();
        assert_eq!(
            requests,
            [
                (1, ProductRequest::Search("Samsung 990 Pro".into())),
                (
                    3,
                    ProductRequest::ProductPage("https://geizhals.de/x-a1.html".into())
                ),
            ]
        );
    }

    #[test]
    fn url_column_alone_is_enough() {
        let requests = requests_in("url\nhttps://geizhals.de/x-a1.html\n").unwrap();
        assert_eq!(requests.len(), 1);
    }

    #[test]
    fn rejects_file_without_known_columns() {
        assert!(requests_in("name,price\nfoo,1\n").is_err());
    }
}
