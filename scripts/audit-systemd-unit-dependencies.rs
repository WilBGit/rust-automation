use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const MAX_BYTES: u64 = 2_000_000;
const MAX_LINES: usize = 100_000;
const MAX_UNITS: usize = 500;
const UNIT_SUFFIXES: [&str; 8] = [
    ".service", ".socket", ".target", ".mount", ".timer", ".path", ".slice", ".scope",
];

#[derive(Clone, Debug)]
struct Unit {
    name: String,
    dependencies: HashMap<String, Vec<String>>,
}

#[derive(Clone, Debug)]
struct Finding {
    unit: String,
    issue: String,
    details: String,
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

fn add_finding(findings: &mut Vec<Finding>, unit: &str, issue: &str, details: &str) {
    findings.push(Finding {
        unit: unit.to_string(),
        issue: issue.to_string(),
        details: details.to_string(),
    });
}

fn parse_unit(name: &str, text: &str) -> (Unit, Vec<Finding>) {
    let mut dependencies: HashMap<String, Vec<String>> = HashMap::new();
    let mut findings = Vec::new();
    let mut in_unit_section = false;

    for (index, raw_line) in text.lines().enumerate() {
        if index >= MAX_LINES {
            add_finding(&mut findings, name, "line_count_exceeds_limit", "file has more than the supported line count");
            break;
        }
        let content = raw_line.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        if content.starts_with('[') && content.ends_with(']') {
            in_unit_section = content.eq_ignore_ascii_case("[Unit]");
            continue;
        }
        if !in_unit_section {
            continue;
        }
        let Some((key, value)) = content.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !matches!(key, "Requires" | "Wants" | "After" | "Before" | "Conflicts") {
            continue;
        }
        if dependencies.contains_key(key) {
            add_finding(
                &mut findings,
                name,
                "duplicate_dependency_setting",
                key,
            );
        }
        let tokens = dependencies.entry(key.to_string()).or_default();
        let mut seen = HashSet::new();
        for raw_token in value.split_whitespace() {
            let token = raw_token.trim_start_matches('-');
            if token.is_empty() || token == "|" {
                continue;
            }
            if !seen.insert(token.to_string()) {
                add_finding(
                    &mut findings,
                    name,
                    "duplicate_dependency_token",
                    &format!("key={key};token={token}"),
                );
            }
            if token == name {
                add_finding(
                    &mut findings,
                    name,
                    "self_dependency",
                    &format!("key={key};token={token}"),
                );
            }
            tokens.push(token.to_string());
        }
    }

    (Unit { name: name.to_string(), dependencies }, findings)
}

fn is_unit_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("");
    UNIT_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

fn validate_regular_file(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| format!("could not inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{} must be a regular non-symlink file", path.display()));
    }
    if metadata.len() > MAX_BYTES {
        return Err(format!("{} exceeds the 2 MB safety limit", path.display()));
    }
    Ok(())
}

fn load_units(file: Option<PathBuf>, directory: Option<PathBuf>) -> Result<(Vec<Unit>, Vec<Finding>), String> {
    let mut paths = Vec::new();
    if let Some(path) = file {
        validate_regular_file(&path)?;
        paths.push(path);
    } else if let Some(path) = directory {
        let metadata = fs::symlink_metadata(&path).map_err(|error| format!("could not inspect {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("directory must be a regular non-symlink directory".to_string());
        }
        let entries = fs::read_dir(&path).map_err(|error| format!("could not read directory: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("could not enumerate directory: {error}"))?;
            let candidate = entry.path();
            let metadata = fs::symlink_metadata(&candidate).map_err(|error| format!("could not inspect {}: {error}", candidate.display()))?;
            if metadata.file_type().is_symlink() || !metadata.is_file() || !is_unit_file(&candidate) {
                continue;
            }
            if metadata.len() > MAX_BYTES {
                return Err(format!("{} exceeds the 2 MB safety limit", candidate.display()));
            }
            paths.push(candidate);
        }
        paths.sort();
    }
    if paths.len() > MAX_UNITS {
        return Err(format!("unit count exceeds {MAX_UNITS}"));
    }

    let mut units = Vec::new();
    let mut findings = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| format!("unit filename is not valid UTF-8: {}", path.display()))?;
        let text = fs::read_to_string(&path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
        let (unit, mut unit_findings) = parse_unit(name, &text);
        units.push(unit);
        findings.append(&mut unit_findings);
    }
    Ok((units, findings))
}

fn build_graph(units: &HashMap<String, Unit>) -> HashMap<String, Vec<String>> {
    let mut graph: HashMap<String, Vec<String>> = units.keys().map(|name| (name.clone(), Vec::new())).collect();
    for unit in units.values() {
        if let Some(after) = unit.dependencies.get("After") {
            for dependency in after {
                if units.contains_key(dependency) {
                    graph.entry(unit.name.clone()).or_default().push(dependency.clone());
                }
            }
        }
        if let Some(before) = unit.dependencies.get("Before") {
            for dependency in before {
                if units.contains_key(dependency) {
                    graph.entry(dependency.clone()).or_default().push(unit.name.clone());
                }
            }
        }
    }
    graph
}

fn visit_cycles(
    node: &str,
    graph: &HashMap<String, Vec<String>>,
    states: &mut HashMap<String, u8>,
    stack: &mut Vec<String>,
    seen: &mut HashSet<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    match states.get(node).copied().unwrap_or(0) {
        1 => {
            if let Some(position) = stack.iter().position(|value| value == node) {
                let mut cycle = stack[position..].to_vec();
                cycle.push(node.to_string());
                let key = cycle.join("->");
                if seen.insert(key) {
                    cycles.push(cycle);
                }
            }
            return;
        }
        2 => return,
        _ => {}
    }
    states.insert(node.to_string(), 1);
    stack.push(node.to_string());
    let neighbors = graph.get(node).cloned().unwrap_or_default();
    for neighbor in neighbors {
        visit_cycles(&neighbor, graph, states, stack, seen, cycles);
    }
    stack.pop();
    states.insert(node.to_string(), 2);
}

fn print_report(units: &[Unit], findings: &[Finding], cycles: &[Vec<String>]) {
    let mut rows = Vec::new();
    for finding in findings {
        rows.push(format!(
            "{{\"unit\":{},\"issue\":{},\"details\":{}}}",
            json_escape(&finding.unit),
            json_escape(&finding.issue),
            json_escape(&finding.details)
        ));
    }
    for cycle in cycles {
        rows.push(format!(
            "{{\"unit\":{},\"issue\":\"ordering_cycle\",\"details\":{}}}",
            json_escape(cycle.first().map(String::as_str).unwrap_or("")),
            json_escape(&cycle.join(" -> "))
        ));
    }
    println!(
        "{{\"unit_count\":{},\"finding_count\":{},\"ok\":{},\"findings\":[{}],\"note\":\"Read-only lexical review of [Unit] dependency declarations. Only files supplied or directly inside --directory are read; systemd manager state, drop-ins, generated dependencies, and line continuations are not resolved.\"}}",
        units.len(),
        rows.len(),
        rows.is_empty(),
        rows.join(",")
    );
}

fn main() {
    let mut arguments = env::args().skip(1);
    let mut file: Option<PathBuf> = None;
    let mut directory: Option<PathBuf> = None;
    while let Some(argument) = arguments.next() {
        if argument == "--help" || argument == "-h" {
            println!("Usage: audit-systemd-unit-dependencies --file PATH | --directory PATH");
            return;
        } else if argument == "--file" {
            file = arguments.next().map(PathBuf::from);
        } else if let Some(value) = argument.strip_prefix("--file=") {
            file = Some(PathBuf::from(value));
        } else if argument == "--directory" {
            directory = arguments.next().map(PathBuf::from);
        } else if let Some(value) = argument.strip_prefix("--directory=") {
            directory = Some(PathBuf::from(value));
        } else {
            eprintln!("input error: unknown argument");
            process::exit(2);
        }
    }
    if file.is_some() == directory.is_some() {
        eprintln!("input error: supply exactly one of --file PATH or --directory PATH");
        process::exit(2);
    }

    let (units, findings) = match load_units(file, directory) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("input error: {error}");
            process::exit(2);
        }
    };
    let unit_map: HashMap<String, Unit> = units
        .iter()
        .cloned()
        .map(|unit| (unit.name.clone(), unit))
        .collect();

    let graph = build_graph(&unit_map);
    let mut states = HashMap::new();
    let mut stack = Vec::new();
    let mut seen_cycles = HashSet::new();
    let mut cycles = Vec::new();
    for name in graph.keys() {
        visit_cycles(name, &graph, &mut states, &mut stack, &mut seen_cycles, &mut cycles);
    }
    print_report(&units, &findings, &cycles);
    if !findings.is_empty() || !cycles.is_empty() {
        process::exit(1);
    }
}
