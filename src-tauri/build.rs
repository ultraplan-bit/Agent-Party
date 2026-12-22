fn main() {
    tauri_build::build();

    // Windows: Embed Common Controls v6 manifest for test binaries
    //
    // When running `cargo test`, the generated test executables don't include
    // the standard Tauri application manifest. Without Common Controls v6,
    // `tauri::test` calls fail with STATUS_ENTRYPOINT_NOT_FOUND.
    //
    // This workaround:
    // 1. Embeds the manifest into test binaries via /MANIFEST:EMBED
    // 2. Uses /MANIFEST:NO for the main binary to avoid duplicate resources
    //    (Tauri already handles manifest embedding for the app binary)
    #[cfg(target_os = "windows")]
    {
        let manifest_dir = std::path::PathBuf::from(
            std::env::var("CARGO_MANIFEST_DIR").expect("missing CARGO_MANIFEST_DIR"),
        );
        let manifest_path = manifest_dir.join("common-controls.manifest");
        let manifest_arg = format!("/MANIFESTINPUT:{}", manifest_path.display());

        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg={}", manifest_arg);
        // Avoid duplicate manifest resources in binary builds.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        println!("cargo:rerun-if-changed={}", manifest_path.display());

        generate_windows_cpa_wix_fragment(&manifest_dir);
    }
}

#[cfg(target_os = "windows")]
fn generate_windows_cpa_wix_fragment(manifest_dir: &std::path::Path) {
    use std::fs;

    let cpa_mod_path = manifest_dir
        .join("..")
        .join("crates")
        .join("agent-party-core")
        .join("src")
        .join("cpa")
        .join("mod.rs");
    println!("cargo:rerun-if-changed={}", cpa_mod_path.display());
    let cpa_core_dir = manifest_dir.join("resources").join("cpa-core");
    println!("cargo:rerun-if-changed={}", cpa_core_dir.display());

    let core_version = extract_cpa_core_version(&cpa_mod_path);
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let arch_spec = match target_arch.as_str() {
        "x86_64" => Some(("amd64", "E7B48E24-8F43-4F2A-A39C-7145B2A9A101")),
        "aarch64" => Some(("aarch64", "E7B48E24-8F43-4F2A-A39C-7145B2A9A102")),
        _ => None,
    };

    let content = match (core_version, arch_spec) {
        (Some(version), Some((go_arch, guid))) => {
            let asset_name = format!("CLIProxyAPI_{version}_windows_{go_arch}.zip");
            let archive_path = cpa_core_dir.join(&asset_name);
            println!("cargo:rerun-if-changed={}", archive_path.display());
            if archive_path.is_file() {
                let escaped_source = xml_escape(&archive_path.to_string_lossy());
                let escaped_name = xml_escape(&asset_name);
                // Per-user MSI components under LocalAppDataFolder must use an HKCU
                // RegistryValue as KeyPath (ICE38) and declare RemoveFolder on uninstall (ICE64).
                format!(
                    concat!(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                        "<Wix xmlns=\"http://schemas.microsoft.com/wix/2006/wi\">\n",
                        "  <Fragment>\n",
                        "    <DirectoryRef Id=\"INSTALLDIR\">\n",
                        "      <Directory Id=\"CpaCoreDir\" Name=\"cpa-core\">\n",
                        "        <Component Id=\"CpaCoreArchive\" Guid=\"{guid}\" Win64=\"yes\">\n",
                        "          <File Id=\"CpaCoreArchiveFile\" Source=\"{source}\" Name=\"{name}\" KeyPath=\"no\" Checksum=\"yes\" />\n",
                        "          <RemoveFolder Id=\"RemoveCpaCoreDir\" Directory=\"CpaCoreDir\" On=\"uninstall\" />\n",
                        "          <RegistryValue Root=\"HKCU\" Key=\"Software\\agentparty\\Agent Party\" Name=\"CpaCoreArchive\" Type=\"integer\" Value=\"1\" KeyPath=\"yes\" />\n",
                        "        </Component>\n",
                        "      </Directory>\n",
                        "    </DirectoryRef>\n",
                        "    <ComponentGroup Id=\"CpaCoreGroup\">\n",
                        "      <ComponentRef Id=\"CpaCoreArchive\" />\n",
                        "    </ComponentGroup>\n",
                        "  </Fragment>\n",
                        "</Wix>\n"
                    ),
                    guid = guid,
                    source = escaped_source,
                    name = escaped_name
                )
            } else {
                empty_cpa_wix_fragment()
            }
        }
        _ => empty_cpa_wix_fragment(),
    };

    let out_path = manifest_dir.join("wix").join("cpa-core.generated.wxs");
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let unchanged = fs::read_to_string(&out_path)
        .map(|existing| existing == content)
        .unwrap_or(false);
    if !unchanged {
        fs::write(&out_path, content).expect("write wix/cpa-core.generated.wxs");
    }
}

#[cfg(target_os = "windows")]
fn empty_cpa_wix_fragment() -> String {
    concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<Wix xmlns=\"http://schemas.microsoft.com/wix/2006/wi\">\n",
        "  <Fragment>\n",
        "    <ComponentGroup Id=\"CpaCoreGroup\" />\n",
        "  </Fragment>\n",
        "</Wix>\n"
    )
    .to_string()
}

#[cfg(target_os = "windows")]
fn extract_cpa_core_version(path: &std::path::Path) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub const CORE_VERSION:") {
            let start = rest.find('"')? + 1;
            let end = rest[start..].find('"')? + start;
            let version = rest[start..end].trim();
            if !version.is_empty() {
                return Some(version.to_string());
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}
