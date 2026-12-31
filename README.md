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

`calculate-ipv4-subnets.rs` calculates IPv4 network and host ranges from CIDR values, including `/31` and `/32`, without network access or file changes.

```bash
rustc scripts/calculate-ipv4-subnets.rs -O -o calculate-ipv4-subnets
./calculate-ipv4-subnets 192.0.2.17/24 10.0.0.1/31
```

`audit-systemd-service-hardening.rs` reviews common hardening directives in one systemd unit's `[Service]` section. It is a heuristic and does not inspect drop-ins or application requirements.

```bash
rustc scripts/audit-systemd-service-hardening.rs -O -o audit-systemd-service-hardening
./audit-systemd-service-hardening --file ./example.service
```

`forecast-storage-capacity.rs` fits a linear trend to timestamped storage samples and estimates days to capacity. It reads a local CSV only; the estimate is not a guarantee. The required header is `timestamp_unix_seconds,used_bytes,capacity_bytes`.

```bash
rustc scripts/forecast-storage-capacity.rs -D warnings -O -o forecast-storage-capacity
./forecast-storage-capacity ./measurements.csv
```

`compare-directory-inventories.rs` compares two local directory trees by relative file paths and byte sizes. It skips symlinks, performs no writes, and reports at most 1,000 detail rows per difference category.

```bash
rustc scripts/compare-directory-inventories.rs -D warnings -O -o compare-directory-inventories
./compare-directory-inventories ./source ./backup
```

`audit-fstab-mount-options.rs` checks a local Linux fstab file for malformed rows, duplicate mount points, and missing `nodev`, `nosuid`, or `noexec` recommendations on temporary mounts. It does not mount devices or edit the file.

```bash
rustc scripts/audit-fstab-mount-options.rs -D warnings -O -o audit-fstab-mount-options
./audit-fstab-mount-options --file ./fstab
```

`audit-systemd-unit-dependencies.rs` reviews local unit files for duplicate dependency tokens, self references, and cycles among local `After=` and `Before=` declarations. It does not query or modify systemd state.

```bash
rustc scripts/audit-systemd-unit-dependencies.rs -D warnings -O -o audit-systemd-unit-dependencies
./audit-systemd-unit-dependencies --directory ./units
```

`audit-cron-schedule.rs` reviews a user crontab for malformed numeric schedules, duplicate jobs, and unescaped percent commands. It does not execute or modify jobs and does not interpret system crontab user fields.

```bash
rustc scripts/audit-cron-schedule.rs -D warnings -O -o audit-cron-schedule
./audit-cron-schedule --file ./crontab
```

`summarize-request-latency.rs`: Compute p50, p95, p99 and maximum from a bounded stream of nonnegative integer request durations in milliseconds. Compile with Rust 2021 and supply one whole number of milliseconds per line. Input is limited to 16 MiB and one million samples. The JSON uses nearest rank, not interpolated percentiles.

```bash
rustc --edition=2021 scripts/summarize-request-latency.rs -o latency
printf '10\n25\n90\n' | ./latency
```

## Catalog

See [`catalog.json`](./catalog.json) for the machine-readable history of scripts, topics, dates, and SHA-256 hashes.
