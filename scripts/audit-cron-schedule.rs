use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

const MAX_BYTES: u64 = 2_000_000;
const MAX_LINES: usize = 100_000;
const MAX_FINDINGS: usize = 2_000;

#[derive(Debug)]
struct Finding {
    line: usize,
    issue: String,
}

fn push_finding(findings: &mut Vec<Finding>, truncated: &mut bool, line: usize, issue: &str) {
    if findings.len() < MAX_FINDINGS {
        findings.push(Finding {
            line,
            issue: issue.to_string(),
        });
    } else {
        *truncated = true;
    }
}

fn valid_number(value: &str, minimum: u32, maximum: u32) -> bool {
    value
        .parse::<u32>()
        .map(|number| number >= minimum && number <= maximum)
        .unwrap_or(false)
}

fn valid_schedule_field(value: &str, minimum: u32, maximum: u32) -> bool {
    if value.is_empty() {
        return false;
    }
    for token in value.split(',') {
        if token.is_empty() {
            return false;
        }
        let (base, step) = match token.split_once('/') {
            Some((base, step)) => {
                if !valid_number(step, 1, maximum.max(1)) {
                    return false;
                }
                (base, true)
            }
            None => (token, false),
        };
        if base == "*" {
            continue;
        }
        if step && !base.contains('-') {
            return false;
        }
        if let Some((start, end)) = base.split_once('-') {
            if !valid_number(start, minimum, maximum) || !valid_number(end, minimum, maximum) {
                return false;
            }
            if start.parse::<u32>().unwrap_or(0) > end.parse::<u32>().unwrap_or(0) {
                return false;
            }
        } else if !valid_number(base, minimum, maximum) {
            return false;
        }
    }
    true
}

fn has_unescaped_percent(command: &str) -> bool {
    let bytes = command.as_bytes();
    for index in 0..bytes.len() {
        if bytes[index] != b'%' {
            continue;
        }
        let mut backslashes = 0usize;
        let mut cursor = index;
        while cursor > 0 && bytes[cursor - 1] == b'\\' {
            backslashes += 1;
            cursor -= 1;
        }
        if backslashes % 2 == 0 {
            return true;
        }
    }
    false
}

fn is_supported_macro(value: &str) -> bool {
    matches!(value, "@reboot" | "@yearly" | "@annually" | "@monthly" | "@weekly" | "@daily" | "@hourly")
}

fn analyze(text: &str) -> (usize, Vec<Finding>, bool) {
    let mut line_count = 0usize;
    let mut findings = Vec::new();
    let mut findings_truncated = false;
    let mut seen_jobs: HashSet<String> = HashSet::new();
    for (index, raw_line) in text.lines().enumerate() {
        line_count += 1;
        if line_count > MAX_LINES {
            push_finding(&mut findings, &mut findings_truncated, line_count, "line_count_exceeds_limit");
            break;
        }
        let content = raw_line.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        let fields: Vec<&str> = content.split_whitespace().collect();
        let line = index + 1;
        let (schedule, command) = if fields.first().is_some_and(|field| field.starts_with('@')) {
            if fields.len() < 2 {
                push_finding(&mut findings, &mut findings_truncated, line, "macro_missing_command");
                continue;
            }
            if !is_supported_macro(fields[0]) {
                push_finding(&mut findings, &mut findings_truncated, line, "unsupported_schedule_macro");
            }
            (vec![fields[0]], fields[1..].join(" "))
        } else {
            if fields.len() < 6 {
                push_finding(&mut findings, &mut findings_truncated, line, "expected_five_schedule_fields_and_command");
                continue;
            }
            let schedule = fields[0..5].to_vec();
            let ranges = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
            for (field, (minimum, maximum)) in schedule.iter().zip(ranges) {
                if !valid_schedule_field(field, minimum, maximum) {
                    push_finding(&mut findings, &mut findings_truncated, line, "invalid_numeric_schedule_field");
                    break;
                }
            }
            (schedule, fields[5..].join(" "))
        };
        if has_unescaped_percent(&command) {
            push_finding(&mut findings, &mut findings_truncated, line, "unescaped_percent_in_command");
        }
        let key = format!("{}|{}", schedule.join(" "), command);
        if !seen_jobs.insert(key) {
            push_finding(&mut findings, &mut findings_truncated, line, "duplicate_job");
        }
    }
    (line_count, findings, findings_truncated)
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

fn print_report(line_count: usize, findings: &[Finding], findings_truncated: bool) {
    let rows = findings
        .iter()
        .map(|finding| {
            format!(
                "{{\"line\":{},\"issue\":{}}}",
                finding.line,
                json_escape(&finding.issue)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "{{\"line_count\":{line_count},\"finding_count\":{},\"findings_truncated\":{findings_truncated},\"ok\":{},\"findings\":[{rows}],\"note\":\"User crontab review using numeric schedule fields; commands are not executed and system crontab user fields are not interpreted.\"}}",
        findings.len(),
        findings.is_empty(),
    );
}

fn main() {
    let mut args = env::args().skip(1);
    let mut file: Option<String> = None;
    while let Some(argument) = args.next() {
        if argument == "--help" || argument == "-h" {
            println!("Usage: audit-cron-schedule --file PATH");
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
    let (line_count, findings, findings_truncated) = analyze(&text);
    print_report(line_count, &findings, findings_truncated);
    if !findings.is_empty() || findings_truncated {
        process::exit(1);
    }
}