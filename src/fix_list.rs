//! `needs_fixing.csv`: rows the user has to give a new URL, with a search link to find it.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::domain::{NeedsFixing, UrlChange};

#[derive(Serialize, Deserialize)]
struct FixRow {
    line: u64,
    name: String,
    url: String,
    problem: String,
    /// Search works in a browser, just not for this tool.
    search_link: String,
    /// Left empty for the user to fill in.
    new_url: String,
}

pub fn write(path: &Path, rows: &[NeedsFixing]) -> Result<()> {
    let mut writer =
        csv::Writer::from_path(path).with_context(|| format!("can't create {}", path.display()))?;
    for NeedsFixing { request, problem } in rows {
        writer.serialize(FixRow {
            line: request.line,
            name: request.name.clone(),
            url: request.url.clone(),
            problem: problem.clone(),
            search_link: search_link(&request.name, &request.url),
            new_url: String::new(),
        })?;
    }
    Ok(writer.flush()?)
}

/// The rows where the user filled in a new URL.
pub fn read_changes(path: &Path) -> Result<Vec<UrlChange>> {
    let mut reader =
        csv::Reader::from_path(path).with_context(|| format!("can't open {}", path.display()))?;
    let mut changes = Vec::new();
    for row in reader.deserialize::<FixRow>() {
        let row = row.with_context(|| format!("can't read {}", path.display()))?;
        let new_url = row.new_url.trim();
        if !new_url.is_empty() {
            let (line, old_url) = (row.line, row.url.trim().to_string());
            changes.push(UrlChange {
                line,
                old_url,
                new_url: new_url.to_string(),
            });
        }
    }
    Ok(changes)
}

/// Searches on the Geizhals site the row already points to, else on geizhals.de.
fn search_link(name: &str, url: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let host = url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .filter(|host| host.contains("geizhals."))
        .unwrap_or_else(|| "geizhals.de".into());
    let query: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    format!("https://{host}/?fs={query}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_links() {
        assert_eq!(
            search_link("990 Pro", ""),
            "https://geizhals.de/?fs=990+Pro"
        );
        let at = "https://geizhals.at/x-a1.html";
        assert_eq!(search_link("SSD", at), "https://geizhals.at/?fs=SSD");
        assert_eq!(search_link("", at), "");
    }
}
