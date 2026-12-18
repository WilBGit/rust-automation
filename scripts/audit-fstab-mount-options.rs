use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::Path;
use std::process;

const MAX_BYTES: u64 = 2_000_000;
const MAX_LINES: usize = 100_000;

#[derive(Debug)]
struct Finding {
    line: usize,
    issue: String,
    mount_point: Option<String>,
    details: Option<String>,
}

fn decode_fstab_field(value: &str) -> String {
    value
        .replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\134", "\\")
}

fn analyze(text: &str) -> (usize, Vec<Finding>) {
    let mut entries = 0usize;
    let mut findings = Vec::new();
    let mut mount_points: HashMap<String, usize> = HashMap::new();

    for (index, raw_line) in text.lines().enumerate() {
        if index >= MAX_LINES {
            findings.push(Finding {
                line: index + 1,
                issue: "line_count_exceeds_limit".to_string(),
                mount_point: None,
                details: None,
            });
            break;
        }
        let content = raw_line.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        let fields: Vec<&str> = content.split_whitespace().collect();
        if fields.len() != 6 {
            findings.push(Finding {
                line: index + 1,
                issue: "expected_six_fields".to_string(),
                mount_point: None,
                details: Some(format!("found {}", fields.len())),
            });
            continue;
        }
        entries += 1;
        let mount_point = decode_fstab_field(fields[1]);
        if let Some(first_line) = mount_points.insert(mount_point.clone(), index + 1) {
            findings.push(Finding {
                line: index + 1,
                issue: "duplicate_mount_point".to_string(),
                mount_point: Some(mount_point.clone()),
                details: Some(format!("first_seen_line={first_line}")),
            });
        }

        let options: HashSet<&str> = fields[3].split(',').collect();
        let mut required_missing = Vec::new();
        if ["/tmp", "/var/tmp", "/dev/shm"].contains(&mount_point.as_str()) {
            for option in ["nodev", "nosuid", "noexec"] {
                if !options.contains(option) {
                    required_missing.push(option);
                }
            }
            if !required_missing.is_empty() {
                findings.push(Finding {
                    line: index + 1,
                    issue: "temporary_mount_missing_recommended_options".to_string(),
                    mount_point: Some(mount_point),
                    details: Some(required_missing.join(",")),
                });
            }
        }
    }
    (entries, findings)
}

fn json_escape(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if c.is_control() => output.push_str(&format!("\\u{:04x}", c as u32)),
            c => output.push(c),
        }
    }
    output.push('"');
    output
}

fn print_report(entries: usize, findings: &[Finding]) {
    let rows = findings
        .iter()
        .map(|finding| {
            let mount = finding
                .mount_point
                .as_deref()
                .map(json_escape)
                .unwrap_or_else(|| "null".to_string());
            let details = finding
                .details
                .as_deref()
                .map(json_escape)
                .unwrap_or_else(|| "null".to_string());
            format!(
                "{{\"line\":{},\"issue\":{},\"mount_point\":{},\"details\":{}}}",
                finding.line,
                json_escape(&finding.issue),
                mount,
                details
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "{{\"entry_count\":{entries},\"finding_count\":{},\"ok\":{},\"findings\":[{rows}],\"note\":\"Read-only fstab review; device availability and mount behavior are not tested. Recommended flags may not fit every workload.\"}}",
        findings.len(),
        findings.is_empty()
    );
}

fn main() {
    let mut args = env::args().skip(1);
    let mut file: Option<String> = None;
    while let Some(argument) = args.next() {
        if argument == "--help" || argument == "-h" {
            println!("Usage: audit-fstab-mount-options --file PATH");
            return;
        } else if argument == "--file" {
            file = args.next();
        } else if let Some(value) = argument.strip_prefix("--file=") {
            file = Some(value.to_string());
        } else {
            eprintln!("input error: unknown argument");
            process::exit(2);
        }
    }
    let Some(file) = file else {
        eprintln!("input error: supply --file PATH");
        process::exit(2);
    };
    let path = Path::new(&file);
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("input error: could not inspect input: {error}");
            process::exit(2);
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        eprintln!("input error: input must be a regular non-symlink file");
        process::exit(2);
    }
    if metadata.len() > MAX_BYTES {
        eprintln!("input error: input exceeds 2 MB safety limit");
        process::exit(2);
    }
    let text = match fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("input error: could not read UTF-8 input: {error}");
            process::exit(2);
        }
    };
    let (entries, findings) = analyze(&text);
    print_report(entries, &findings);
    if !findings.is_empty() {
        process::exit(1);
    }
}
