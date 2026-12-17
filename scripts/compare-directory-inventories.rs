//! Compare two local directory trees by relative path and file size.
//!
//! Build: rustc scripts/compare-directory-inventories.rs -D warnings -O -o compare-directory-inventories
//! Usage: ./compare-directory-inventories LEFT_DIR RIGHT_DIR
//! This read-only inventory skips symlinks and special files, makes no network
//! requests, and reports at most 1,000 detail rows per difference category.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process;
use std::time::{Duration, Instant};

const MAX_FILES: usize = 100_000;
const MAX_REPORTED_ROWS: usize = 1_000;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
struct Difference {
    left_only_count: usize,
    right_only_count: usize,
    size_mismatch_count: usize,
    left_only: Vec<String>,
    right_only: Vec<String>,
    size_mismatches: Vec<(String, u64, u64)>,
}

fn json_string(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            value if value.is_control() => output.push('?'),
            value => output.push(value),
        }
    }
    output.push('"');
    output
}

fn normalized_relative(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|_| "cannot derive relative path")?;
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    Ok(parts.join("/"))
}

fn collect_tree(root: &Path) -> Result<BTreeMap<String, u64>, String> {
    let root_info = fs::symlink_metadata(root).map_err(|_| "cannot inspect directory root")?;
    if root_info.file_type().is_symlink() || !root_info.is_dir() {
        return Err("each root must be an existing non-symlink directory".into());
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut pending = vec![root.to_path_buf()];
    let mut files = BTreeMap::new();
    while let Some(directory) = pending.pop() {
        if Instant::now() > deadline {
            return Err("directory scan exceeded 30 seconds".into());
        }
        let mut entries = fs::read_dir(&directory)
            .map_err(|_| "cannot read a directory in the tree")?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "cannot enumerate a directory in the tree")?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if Instant::now() > deadline {
                return Err("directory scan exceeded 30 seconds".into());
            }
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|_| "cannot inspect a tree entry")?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                if files.len() >= MAX_FILES {
                    return Err(format!("tree contains more than {MAX_FILES} regular files"));
                }
                files.insert(normalized_relative(root, &path)?, metadata.len());
            }
        }
    }
    Ok(files)
}

fn compare(left: &BTreeMap<String, u64>, right: &BTreeMap<String, u64>) -> Difference {
    let paths: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
    let mut difference = Difference::default();
    for path in paths {
        match (left.get(path), right.get(path)) {
            (Some(_), None) => {
                difference.left_only_count += 1;
                if difference.left_only.len() < MAX_REPORTED_ROWS {
                    difference.left_only.push(path.clone());
                }
            }
            (None, Some(_)) => {
                difference.right_only_count += 1;
                if difference.right_only.len() < MAX_REPORTED_ROWS {
                    difference.right_only.push(path.clone());
                }
            }
            (Some(left_size), Some(right_size)) if left_size != right_size => {
                difference.size_mismatch_count += 1;
                if difference.size_mismatches.len() < MAX_REPORTED_ROWS {
                    difference.size_mismatches.push((path.clone(), *left_size, *right_size));
                }
            }
            _ => {}
        }
    }
    difference
}

fn output_json(left_count: usize, right_count: usize, difference: &Difference) {
    let left_only = difference.left_only.iter().map(|path| json_string(path)).collect::<Vec<_>>().join(",");
    let right_only = difference.right_only.iter().map(|path| json_string(path)).collect::<Vec<_>>().join(",");
    let mismatches = difference.size_mismatches.iter().map(|(path, left, right)| {
        format!("{{\"path\":{},\"left_bytes\":{},\"right_bytes\":{}}}", json_string(path), left, right)
    }).collect::<Vec<_>>().join(",");
    let difference_count = difference.left_only_count + difference.right_only_count + difference.size_mismatch_count;
    println!(
        "{{\"left_file_count\":{},\"right_file_count\":{},\"difference_count\":{},\"left_only_count\":{},\"right_only_count\":{},\"size_mismatch_count\":{},\"left_only\":[{}],\"right_only\":[{}],\"size_mismatches\":[{}],\"truncated_details\":{},\"ok\":{},\"note\":{}}}",
        left_count, right_count, difference_count, difference.left_only_count,
        difference.right_only_count, difference.size_mismatch_count, left_only,
        right_only, mismatches,
        difference.left_only_count > MAX_REPORTED_ROWS || difference.right_only_count > MAX_REPORTED_ROWS || difference.size_mismatch_count > MAX_REPORTED_ROWS,
        difference_count == 0,
        json_string("Compares paths and byte sizes only; symlinks and special files are skipped."),
    );
}

fn run() -> Result<(), String> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    if arguments.len() == 1 && (arguments[0] == "--help" || arguments[0] == "-h") {
        println!("Usage: compare-directory-inventories LEFT_DIR RIGHT_DIR");
        return Ok(());
    }
    if arguments.len() != 2 {
        return Err("Usage: compare-directory-inventories LEFT_DIR RIGHT_DIR".into());
    }
    let left = collect_tree(&PathBuf::from(&arguments[0]))?;
    let right = collect_tree(&PathBuf::from(&arguments[1]))?;
    let difference = compare(&left, &right);
    output_json(left.len(), right.len(), &difference);
    if difference.left_only_count + difference.right_only_count + difference.size_mismatch_count == 0 {
        Ok(())
    } else {
        Err("directory differences were reported".into())
    }
}

fn main() {
    if let Err(message) = run() {
        if message != "directory differences were reported" {
            eprintln!("{message}");
            process::exit(2);
        }
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{compare, Difference};
    use std::collections::BTreeMap;

    #[test]
    fn reports_missing_and_changed_paths() {
        let left = BTreeMap::from([
            ("same.txt".to_string(), 4),
            ("left.txt".to_string(), 2),
            ("changed.txt".to_string(), 3),
        ]);
        let right = BTreeMap::from([
            ("same.txt".to_string(), 4),
            ("right.txt".to_string(), 1),
            ("changed.txt".to_string(), 5),
        ]);
        let actual = compare(&left, &right);
        assert_eq!(actual.left_only_count, 1);
        assert_eq!(actual.right_only_count, 1);
        assert_eq!(actual.size_mismatch_count, 1);
        assert_eq!(actual.left_only, vec!["left.txt"]);
        assert_eq!(actual.right_only, vec!["right.txt"]);
        assert_eq!(actual.size_mismatches, vec![("changed.txt".to_string(), 3, 5)]);
        let _: Difference = actual;
    }
}
