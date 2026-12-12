//! Read-only Cargo.lock metadata audit with no network access.
//!
//! Usage:
//!   rustc scripts/audit-cargo-lock.rs -O -o /tmp/audit-cargo-lock
//!   /tmp/audit-cargo-lock --file ./Cargo.lock

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::PathBuf;

const DEFAULT_MAX_BYTES: usize = 2_000_000;

fn json_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push('?'),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn print_usage() {
    eprintln!("Usage: audit-cargo-lock --file PATH [--max-bytes N]");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut file: Option<PathBuf> = None;
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--file" => {
                index += 1;
                if index >= args.len() {
                    print_usage();
                    std::process::exit(2);
                }
                file = Some(PathBuf::from(&args[index]));
            }
            "--max-bytes" => {
                index += 1;
                if index >= args.len() {
                    print_usage();
                    std::process::exit(2);
                }
                max_bytes = args[index].parse::<usize>().unwrap_or_else(|_| {
                    eprintln!("--max-bytes must be an integer");
                    std::process::exit(2);
                });
            }
            "--help" | "-h" => {
                print_usage();
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_usage();
                std::process::exit(2);
            }
        }
        index += 1;
    }

    let path = file.unwrap_or_else(|| PathBuf::from("Cargo.lock"));
    let bytes = fs::read(&path).unwrap_or_else(|err| {
        eprintln!("read failed: {err}");
        std::process::exit(1);
    });
    if bytes.len() > max_bytes {
        eprintln!("file exceeds --max-bytes ({})", max_bytes);
        std::process::exit(1);
    }
    let text = String::from_utf8(bytes).unwrap_or_else(|_| {
        eprintln!("file is not valid UTF-8");
        std::process::exit(1);
    });

    let mut packages: Vec<BTreeMap<String, String>> = Vec::new();
    let mut current: Option<BTreeMap<String, String>> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line == "[[package]]" {
            if let Some(package) = current.take() {
                packages.push(package);
            }
            current = Some(BTreeMap::new());
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim().trim_matches('"').to_string();
        if let Some(package) = current.as_mut() {
            if matches!(key, "name" | "version" | "source" | "checksum") {
                package.insert(key.to_string(), value);
            }
        }
    }
    if let Some(package) = current {
        packages.push(package);
    }

    let mut names = BTreeMap::<String, usize>::new();
    let mut missing_version = 0usize;
    let mut missing_source = 0usize;
    let mut missing_checksum = 0usize;
    for package in &packages {
        if let Some(name) = package.get("name") {
            *names.entry(name.clone()).or_default() += 1;
        }
        if !package.contains_key("version") { missing_version += 1; }
        if !package.contains_key("source") { missing_source += 1; }
        if !package.contains_key("checksum") { missing_checksum += 1; }
    }
    let duplicates: BTreeSet<String> = names.into_iter()
        .filter_map(|(name, count)| if count > 1 { Some(name) } else { None })
        .collect();

    let duplicate_json = duplicates.iter().map(|v| json_string(v)).collect::<Vec<_>>().join(",");
    println!("{{\"file\":{},\"package_count\":{},\"missing_version\":{},\"missing_source\":{},\"missing_checksum\":{},\"duplicate_names\":[{}]}}",
        json_string(path.to_string_lossy().as_ref()), packages.len(), missing_version, missing_source, missing_checksum, duplicate_json);
}
