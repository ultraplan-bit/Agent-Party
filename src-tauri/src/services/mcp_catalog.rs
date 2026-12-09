//! Read MCP catalog entries from a repository without installing or running them.

use std::{fs, path::Path};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use super::skill::{SkillRepo, SkillService};

const MAX_CATALOG_FILE_BYTES: u64 = 1024 * 1024;

pub async fn scan_repo(service: &SkillService, repo: &SkillRepo) -> Result<Value> {
    let (directory, _) = service.download_repo_bounded(repo).await?;
    let repo_url = format!("https://{}/{}/{}", repo.host, repo.owner, repo.name);
    tokio::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        scan_directory(directory.path(), &repo_url, &mut entries)?;
        if entries.is_empty() {
            bail!("No MCP catalog found. Expected JSON entries or an mcpServers object.");
        }
        Ok(json!({ "entries": entries }))
    })
    .await?
}

fn scan_directory(directory: &Path, repo_url: &str, entries: &mut Vec<Value>) -> Result<()> {
    let mut files = fs::read_dir(directory)?.collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|file| file.file_name());
    for file in files {
        let file_type = file.file_type()?;
        let path = file.path();
        if file_type.is_dir() {
            scan_directory(&path, repo_url, entries)?;
            continue;
        }
        if !file_type.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        if file.metadata()?.len() > MAX_CATALOG_FILE_BYTES {
            continue;
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let catalog_entries =
            if let Some(servers) = value.get("mcpServers").and_then(Value::as_object) {
                servers
                    .iter()
                    .map(|(id, server)| json!({ "id": id, "name": id, "server": server }))
                    .collect()
            } else if let Some(list) = value.get("entries").and_then(Value::as_array) {
                list.clone()
            } else if let Some(list) = value
                .as_array()
                .filter(|list| list.iter().any(|item| item.get("server").is_some()))
            {
                list.clone()
            } else {
                continue;
            };
        for mut entry in catalog_entries {
            if let Some(entry) = entry.as_object_mut() {
                entry
                    .entry("repoUrl")
                    .or_insert_with(|| Value::String(repo_url.to_string()));
            }
            entries.push(entry);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_scan_reads_catalogs_and_mcp_configs_without_running_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        fs::write(dir.path().join("package.json"), r#"{"name":"example"}"#).unwrap();
        fs::write(
            dir.path().join(".mcp.json"),
            r#"{"mcpServers":{"search":{"command":"npx","args":["search-mcp"]}}}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("nested/catalog.json"),
            r#"{"entries":[{"id":"remote","server":{"url":"https://example.com/mcp"}}]}"#,
        )
        .unwrap();
        fs::write(dir.path().join("broken.json"), "not JSON").unwrap();
        let mut entries = Vec::new();
        scan_directory(
            dir.path(),
            "https://github.com/example/catalog",
            &mut entries,
        )
        .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["id"], "search");
        assert_eq!(entries[0]["server"]["args"][0], "search-mcp");
        assert_eq!(entries[1]["id"], "remote");
        assert_eq!(entries[1]["repoUrl"], "https://github.com/example/catalog");
    }
}
