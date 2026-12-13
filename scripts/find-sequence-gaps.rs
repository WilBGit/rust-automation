//! Find missing record IDs in an inclusive range without expanding the range.
//! Build: rustc scripts/find-sequence-gaps.rs -O -o find-sequence-gaps
//! Usage: ./find-sequence-gaps 1 5000 ids.txt
//!
//! Supply a local text file with one unsigned 64-bit decimal ID per line, in
//! any order. Repeats are harmless; out-of-range IDs are errors. An empty file
//! means the entire range is missing. Input limits: 8 MiB and 500,000 records.
//! JSON uses decimal strings for endpoints and missing count to avoid precision
//! loss. Only the first 100 gaps are listed. Exit: 0 complete, 1 gaps, 2 error.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process;

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RECORDS: usize = 500_000;
const MAX_GAPS: usize = 100;
const USAGE: &str = "Usage: find-sequence-gaps FIRST LAST FILE";

fn id(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn read_ids(path: &Path, first: u64, last: u64) -> Result<Vec<u64>, String> {
    let meta = fs::metadata(path).map_err(|_| "Cannot inspect input")?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("Expected a regular file no larger than 8 MiB".into());
    }
    let mut text = String::new();
    File::open(path)
        .map_err(|_| "Cannot open input")?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Cannot read UTF-8 text")?;
    if text.len() as u64 > MAX_BYTES {
        return Err("Input exceeds 8 MiB".into());
    }

    let mut ids = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_RECORDS {
            return Err("Input exceeds 500000 records".into());
        }
        let value = id(line.trim())
            .filter(|n| (first..=last).contains(n))
            .ok_or_else(|| format!("Invalid or out-of-range ID on line {}", index + 1))?;
        ids.push(value);
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn run() -> Result<bool, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{}", USAGE);
        return Ok(false);
    }
    if args.len() != 3 {
        return Err(USAGE.into());
    }
    let parse = |arg: &OsStr| arg.to_str().and_then(id).ok_or("Invalid range endpoint");
    let first = parse(&args[0])?;
    let last = parse(&args[1])?;
    if last < first {
        return Err("LAST must be at least FIRST".into());
    }
    let ids = read_ids(Path::new(&args[2]), first, last)?;
    // The sentinel and total span can both exceed u64::MAX by one.
    let end = u128::from(last) + 1;
    let mut next = u128::from(first);
    let missing = end - next - ids.len() as u128;
    let mut gap_count = 0;
    let mut ranges = Vec::new();
    for value in ids.into_iter().map(u128::from).chain(std::iter::once(end)) {
        if value > next {
            gap_count += 1;
            if ranges.len() < MAX_GAPS {
                ranges.push(format!("[\"{}\",\"{}\"]", next, value - 1));
            }
        }
        next = value + 1;
    }
    println!(
        "{{\"missing_count\":\"{}\",\"gap_count\":{},\"truncated\":{},\"missing_ranges\":[{}]}}",
        missing,
        gap_count,
        gap_count > ranges.len(),
        ranges.join(",")
    );
    Ok(missing > 0)
}

fn main() {
    match run() {
        Ok(false) => (),
        Ok(true) => process::exit(1),
        Err(message) => {
            eprintln!("{}", message);
            process::exit(2);
        }
    }
}
