//! Summarize a stream of request times in whole milliseconds (nearest rank).
//! Build: rustc --edition=2021 scripts/summarize-request-latency.rs -o latency
//! Usage: printf '10\n25\n90\n' | ./latency

use std::io::{self, Read};
use std::process;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RECORDS: usize = 1_000_000;

fn run() -> Result<(), &'static str> {
    let mut text = String::new();
    io::stdin()
        .lock()
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Input must be readable UTF-8.")?;
    if text.len() as u64 > MAX_BYTES {
        return Err("Input exceeds 16 MiB.");
    }
    let mut samples = Vec::new();
    for line in text.lines() {
        if samples.len() == MAX_RECORDS {
            return Err("Input exceeds one million samples.");
        }
        let value = line.trim().parse::<u64>()
            .map_err(|_| "Expected one nonnegative integer per line, in milliseconds.")?;
        samples.push(value);
    }
    let n = samples.len();
    if n == 0 {
        return Err("No samples supplied.");
    }
    samples.sort_unstable();
    // ceil(n * p / 100) minus one for zero-based indexing.
    let rank = |p: usize| samples[(n * p - 1) / 100];
    println!(
        "{{\"count\":{},\"p50_ms\":{},\"p95_ms\":{},\"p99_ms\":{},\"max_ms\":{}}}",
        n, rank(50), rank(95), rank(99), samples[n - 1]
    );
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{}", message);
        process::exit(2);
    }
}
