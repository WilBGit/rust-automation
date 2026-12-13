# Rust Automation

Practical Rust automation scripts with safe defaults, bounded input, and structured output.

## Repository rules

* Every script has a focused purpose, documentation, and a usage example.
* `catalog.json` is the duplicate guard. Do not add an idea, title, slug, purpose, file, or content hash already present in the catalog.
* Run `python3 tools/validate_catalog.py` before committing.
* Scripts are read-only by default and do not use the network unless explicitly documented.

## Scripts

`audit-cargo-lock.rs` reads a bounded `Cargo.lock` file and reports package count, missing package metadata, and duplicate package names. It never downloads dependencies or changes the lock file.

```bash
rustc scripts/audit-cargo-lock.rs -O -o /tmp/audit-cargo-lock
/tmp/audit-cargo-lock --file ./Cargo.lock
```

`find-sequence-gaps.rs` checks an inclusive range against one unsigned record ID per line, in any order. It reports the missing count and first 100 gaps, returning 1 for gaps or 2 for invalid input.

```bash
rustc scripts/find-sequence-gaps.rs -O -o find-sequence-gaps
./find-sequence-gaps 1 5000 ids.txt
```

## Catalog

See [`catalog.json`](./catalog.json) for the machine-readable history of scripts, topics, dates, and SHA-256 hashes.
