//! The user's product list. Kept as read, other columns included, so it can be written
//! back with corrected URLs.

use std::{fs::File, io::Read, path::Path};

use anyhow::{Context, Result, bail};
use csv::StringRecord;

use crate::domain::{ProductRequest, UrlChange};

const NAME_COLUMNS: [&str; 3] = ["name", "label", "query"];

pub struct InputFile {
    headers: StringRecord,
    /// Each row with its line in the file.
    rows: Vec<(u64, StringRecord)>,
    url_column: usize,
    name_column: Option<usize>,
}

impl InputFile {
    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("can't open {}", path.display()))?;
        Self::from_reader(file).with_context(|| format!("can't read {}", path.display()))
    }

    fn from_reader(input: impl Read) -> Result<Self> {
        let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(input);
        let headers = reader.headers()?.clone();
        let column = |name: &str| {
            headers
                .iter()
                .position(|h| h.trim().eq_ignore_ascii_case(name))
        };
        let Some(url_column) = column("url") else {
            bail!("the header row needs a `url` column (and optionally a `name` column)");
        };
        let name_column = NAME_COLUMNS.iter().find_map(|name| column(name));
        let mut rows = Vec::new();
        for record in reader.records() {
            let record = record?;
            let line = record.position().map_or(0, |position| position.line());
            rows.push((line, record));
        }
        Ok(Self {
            headers,
            rows,
            url_column,
            name_column,
        })
    }

    /// Rows with neither a name nor a URL are skipped.
    pub fn requests(&self) -> Vec<ProductRequest> {
        fn field(row: &StringRecord, column: usize) -> &str {
            row.get(column).unwrap_or_default().trim()
        }
        self.rows
            .iter()
            .map(|(line, row)| ProductRequest {
                line: *line,
                name: self
                    .name_column
                    .map_or("", |column| field(row, column))
                    .to_string(),
                url: field(row, self.url_column).to_string(),
            })
            .filter(|request| !request.name.is_empty() || !request.url.is_empty())
            .collect()
    }

    /// Returns the changes that were skipped because their line no longer has the old URL.
    pub fn replace_urls<'a>(&mut self, changes: &'a [UrlChange]) -> Vec<&'a UrlChange> {
        let url_column = self.url_column;
        let mut skipped = Vec::new();
        for change in changes {
            let row = self.rows.iter_mut().find(|(line, row)| {
                *line == change.line
                    && row.get(url_column).unwrap_or_default().trim() == change.old_url
            });
            let Some((_, row)) = row else {
                skipped.push(change);
                continue;
            };
            let mut fields: Vec<&str> = row.iter().collect();
            fields.resize(fields.len().max(url_column + 1), "");
            fields[url_column] = &change.new_url;
            *row = StringRecord::from(fields);
        }
        skipped
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let mut writer = csv::WriterBuilder::new()
            .flexible(true)
            .from_path(path)
            .with_context(|| format!("can't create {}", path.display()))?;
        writer.write_record(&self.headers)?;
        for (_, row) in &self.rows {
            writer.write_record(row)?;
        }
        Ok(writer.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "Name,URL,Notes\nSSD,https://geizhals.de/ssd-a1.html,keep me\n,,\nGPU,,\n";

    #[test]
    fn reads_requests_with_their_lines() {
        let requests = InputFile::from_reader(LIST.as_bytes()).unwrap().requests();
        let lines: Vec<_> = requests.iter().map(|r| (r.line, r.name.as_str())).collect();
        assert_eq!(lines, [(2, "SSD"), (4, "GPU")]);
        assert_eq!(requests[0].url, "https://geizhals.de/ssd-a1.html");
    }

    #[test]
    fn replaces_urls_and_keeps_other_columns() {
        let mut list = InputFile::from_reader(LIST.as_bytes()).unwrap();
        let change = |line, old_url: &str, new_url: &str| UrlChange {
            line,
            old_url: old_url.into(),
            new_url: new_url.into(),
        };
        let changes = [
            change(
                2,
                "https://geizhals.de/ssd-a1.html",
                "https://geizhals.de/new-ssd-a1.html",
            ),
            change(4, "", "https://geizhals.de/gpu-a2.html"),
            change(2, "https://geizhals.de/edited-meanwhile-a9.html", "x"),
        ];
        let skipped = list.replace_urls(&changes);
        assert_eq!(skipped.len(), 1);
        assert_eq!(
            &list.rows[0].1,
            &StringRecord::from(vec![
                "SSD",
                "https://geizhals.de/new-ssd-a1.html",
                "keep me"
            ])
        );
        assert_eq!(list.requests()[1].url, "https://geizhals.de/gpu-a2.html");
    }

    #[test]
    fn example_csv_is_a_valid_template() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("example.csv");
        let requests = InputFile::read(&example).unwrap().requests();
        let checked = crate::domain::CheckedInput::new(requests);
        assert_eq!((checked.usable.len(), checked.unusable.len()), (3, 0));
    }
}
