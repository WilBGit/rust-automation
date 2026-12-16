//! Estimate time to a storage capacity from historical usage measurements.
//!
//! Build: rustc scripts/forecast-storage-capacity.rs -D warnings -O -o forecast-storage-capacity
//! Usage: ./forecast-storage-capacity measurements.csv
//! CSV header: timestamp_unix_seconds,used_bytes,capacity_bytes
//! The read-only linear trend is an estimate, not a guarantee. It uses all
//! samples, requires a consistent capacity, and makes no network requests.

use std::env;
use std::fs;
use std::path::Path;
use std::process;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;
const DAY_SECONDS: f64 = 86_400.0;
const HEADER: &str = "timestamp_unix_seconds,used_bytes,capacity_bytes";

#[derive(Clone, Copy)]
struct Sample {
    timestamp: i64,
    used: u64,
    capacity: u64,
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

fn parse_samples(text: &str) -> Result<Vec<Sample>, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some(HEADER) {
        return Err(format!("expected CSV header: {HEADER}"));
    }
    let mut samples = Vec::new();
    for (index, raw) in lines.enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if samples.len() >= MAX_ROWS {
            return Err(format!("input exceeds {MAX_ROWS} measurement rows"));
        }
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() != 3 {
            return Err(format!("CSV line {} must have exactly three columns", index + 2));
        }
        let timestamp = fields[0]
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid timestamp on CSV line {}", index + 2))?;
        let used = fields[1]
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("invalid used byte count on CSV line {}", index + 2))?;
        let capacity = fields[2]
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("invalid capacity byte count on CSV line {}", index + 2))?;
        if capacity == 0 || used > capacity {
            return Err(format!("used bytes must not exceed a positive capacity on CSV line {}", index + 2));
        }
        samples.push(Sample { timestamp, used, capacity });
    }
    if samples.len() < 2 {
        return Err("at least two measurements are required".into());
    }
    samples.sort_by_key(|sample| sample.timestamp);
    for pair in samples.windows(2) {
        if pair[0].timestamp == pair[1].timestamp {
            return Err("measurement timestamps must be unique".into());
        }
        if pair[0].capacity != pair[1].capacity {
            return Err("capacity must be consistent across all measurements".into());
        }
    }
    Ok(samples)
}

fn forecast(samples: &[Sample]) -> (f64, Option<f64>, &'static str) {
    let origin = samples[0].timestamp;
    let xs: Vec<f64> = samples
        .iter()
        .map(|sample| ((i128::from(sample.timestamp) - i128::from(origin)) as f64) / DAY_SECONDS)
        .collect();
    let ys: Vec<f64> = samples.iter().map(|sample| sample.used as f64).collect();
    let mean_x = xs.iter().sum::<f64>() / xs.len() as f64;
    let mean_y = ys.iter().sum::<f64>() / ys.len() as f64;
    let covariance = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum::<f64>();
    let variance = xs.iter().map(|x| (x - mean_x).powi(2)).sum::<f64>();
    let slope = covariance / variance;
    let latest = samples[samples.len() - 1];
    let status = if slope > 0.0 {
        "growing"
    } else if slope < 0.0 {
        "declining"
    } else {
        "flat"
    };
    let days = if slope > 0.0 {
        Some((latest.capacity - latest.used) as f64 / slope)
    } else {
        None
    };
    (slope, days, status)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("Usage: forecast-storage-capacity CSV_FILE");
        return Ok(());
    }
    if args.len() != 1 {
        return Err("Usage: forecast-storage-capacity CSV_FILE".into());
    }
    let path = Path::new(&args[0]);
    let metadata = fs::symlink_metadata(path).map_err(|_| "cannot inspect input file")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_BYTES {
        return Err("expected a regular non-symlink CSV file no larger than 2 MiB".into());
    }
    let text = fs::read_to_string(path).map_err(|_| "input must be readable UTF-8 text")?;
    if text.len() as u64 > MAX_BYTES {
        return Err("input exceeds 2 MiB".into());
    }
    let samples = parse_samples(&text)?;
    let capacity = samples[0].capacity;
    let latest = samples[samples.len() - 1];
    let span_days = (i128::from(latest.timestamp) - i128::from(samples[0].timestamp)) as f64 / DAY_SECONDS;
    let (slope, days_to_capacity, status) = forecast(&samples);
    let days_json = days_to_capacity.map(|value| format!("{value:.6}")).unwrap_or_else(|| "null".into());
    println!(
        "{{\"file\":{},\"sample_count\":{},\"span_days\":{:.6},\"used_bytes\":{},\"capacity_bytes\":{},\"growth_bytes_per_day\":{:.6},\"days_to_capacity_estimate\":{},\"trend\":{},\"note\":{}}}",
        json_string(path.to_string_lossy().as_ref()), samples.len(), span_days, latest.used, capacity,
        slope, days_json, json_string(status),
        json_string("Linear extrapolation from historical samples; not a guarantee.")
    );
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        process::exit(2);
    }
}