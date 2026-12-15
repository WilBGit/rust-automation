//! Review systemd service hardening directives in one local unit file.
//!
//! Build: rustc scripts/audit-systemd-service-hardening.rs -O -o audit-systemd-service-hardening
//! Usage: ./audit-systemd-service-hardening --file ./example.service
//! This read-only heuristic checks the [Service] section only. Drop-ins and
//! application-specific requirements are not evaluated; no network or writes.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::process;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const USAGE: &str = "Usage: audit-systemd-service-hardening --file PATH";

#[derive(Debug)]
struct Issue {
    directive: &'static str,
    status: &'static str,
    recommendation: &'static str,
}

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

fn service_directives(text: &str) -> (bool, BTreeMap<String, String>) {
    let mut in_service = false;
    let mut found_service = false;
    let mut directives = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_service = &line[1..line.len() - 1] == "Service";
            found_service |= in_service;
            continue;
        }
        if !in_service {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let name = key.trim();
            if !name.is_empty() {
                directives.insert(name.to_ascii_lowercase(), value.trim().to_ascii_lowercase());
            }
        }
    }
    (found_service, directives)
}

fn evaluate(found_service: bool, values: &BTreeMap<String, String>) -> Vec<Issue> {
    let mut issues = Vec::new();
    if !found_service {
        issues.push(Issue {
            directive: "[Service]",
            status: "missing_section",
            recommendation: "Confirm this is a service unit and review its service settings.",
        });
        return issues;
    }

    for (key, directive, recommendation) in [
        ("nonewprivileges", "NoNewPrivileges", "Consider NoNewPrivileges=true."),
        ("privatetmp", "PrivateTmp", "Consider PrivateTmp=true."),
        ("restrictsuidsgid", "RestrictSUIDSGID", "Consider RestrictSUIDSGID=true."),
    ] {
        match values.get(key) {
            None => issues.push(Issue { directive, status: "not_configured", recommendation }),
            Some(value) if !matches!(value.as_str(), "yes" | "true" | "1") => {
                issues.push(Issue { directive, status: "disabled", recommendation });
            }
            _ => {}
        }
    }

    match values.get("protectsystem") {
        None => issues.push(Issue {
            directive: "ProtectSystem",
            status: "not_configured",
            recommendation: "Consider ProtectSystem=strict or full, after testing application needs.",
        }),
        Some(value) if !matches!(value.as_str(), "strict" | "full") => issues.push(Issue {
            directive: "ProtectSystem",
            status: "weak_or_unrecognized",
            recommendation: "Review ProtectSystem; strict or full provides stronger filesystem protection.",
        }),
        _ => {}
    }
    match values.get("protecthome") {
        None => issues.push(Issue {
            directive: "ProtectHome",
            status: "not_configured",
            recommendation: "Consider ProtectHome=true, read-only, or tmpfs, after testing application needs.",
        }),
        Some(value) if !matches!(value.as_str(), "yes" | "true" | "read-only" | "tmpfs") => issues.push(Issue {
            directive: "ProtectHome",
            status: "weak_or_unrecognized",
            recommendation: "Review ProtectHome; true, read-only, or tmpfs restricts home-directory access.",
        }),
        _ => {}
    }
    if values.get("user").is_some_and(|value| matches!(value.as_str(), "root" | "0")) {
        issues.push(Issue {
            directive: "User",
            status: "explicit_root",
            recommendation: "Review whether this service can run under a dedicated unprivileged account.",
        });
    }
    issues
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut file: Option<PathBuf> = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--file" => {
                if file.is_some() {
                    return Err("--file may be supplied only once".into());
                }
                file = Some(PathBuf::from(args.next().ok_or(USAGE)?));
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown argument: {other}. {USAGE}")),
        }
    }
    let path = file.ok_or(USAGE)?;
    let metadata = fs::symlink_metadata(&path).map_err(|_| "cannot inspect input file")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_BYTES {
        return Err("expected a regular non-symlink file no larger than 2 MiB".into());
    }
    let mut text = String::new();
    File::open(&path)
        .map_err(|_| "cannot open input file")?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "input is not readable UTF-8 text")?;
    if text.len() as u64 > MAX_BYTES {
        return Err("input exceeds 2 MiB".into());
    }

    let (found_service, directives) = service_directives(&text);
    let issues = evaluate(found_service, &directives);
    let issue_json = issues.iter().map(|issue| format!(
        "{{\"directive\":{},\"status\":{},\"recommendation\":{}}}",
        json_string(issue.directive), json_string(issue.status), json_string(issue.recommendation)
    )).collect::<Vec<_>>().join(",");
    println!(
        "{{\"file\":{},\"service_section_found\":{},\"issue_count\":{},\"issues\":[{}],\"note\":{}}}",
        json_string(&path.to_string_lossy()), found_service, issues.len(), issue_json,
        json_string("Heuristic review of this file only; systemd drop-ins and application requirements are not evaluated.")
    );
    if issues.is_empty() { Ok(()) } else { Err("review findings were reported".into()) }
}

fn main() {
    if let Err(message) = run() {
        if message != "review findings were reported" {
            eprintln!("{message}");
            process::exit(2);
        }
        process::exit(1);
    }
}
