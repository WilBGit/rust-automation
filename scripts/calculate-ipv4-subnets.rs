//! Calculate IPv4 network and host ranges from CIDR notation.
//!
//! Build: rustc scripts/calculate-ipv4-subnets.rs -O -o calculate-ipv4-subnets
//! Usage: ./calculate-ipv4-subnets 192.0.2.17/24 10.0.0.1/31
//! No network access or file changes. For /31, both addresses are counted as
//! usable per RFC 3021; for /32, the single address is reported as usable.

use std::env;
use std::net::Ipv4Addr;
use std::process;
use std::str::FromStr;

const MAX_NETWORKS: usize = 1000;
const USAGE: &str = "Usage: calculate-ipv4-subnets CIDR [CIDR ...]";

struct Subnet {
    input: String,
    network: Ipv4Addr,
    broadcast: Ipv4Addr,
    first_host: Ipv4Addr,
    last_host: Ipv4Addr,
    usable_hosts: u64,
    prefix: u8,
}

fn parse_cidr(text: &str) -> Result<Subnet, String> {
    let (address_text, prefix_text) = text.split_once('/').ok_or("CIDR must contain one slash")?;
    if prefix_text.contains('/') || address_text.is_empty() || prefix_text.is_empty() {
        return Err("CIDR must contain an IPv4 address and prefix".into());
    }
    if !prefix_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("prefix must be a decimal integer from 0 to 32".into());
    }
    let prefix: u8 = prefix_text.parse().map_err(|_| "prefix must be from 0 to 32")?;
    if prefix > 32 {
        return Err("prefix must be from 0 to 32".into());
    }
    let address = Ipv4Addr::from_str(address_text).map_err(|_| "invalid IPv4 address")?;
    let value = u32::from(address);
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let network = value & mask;
    let broadcast = network | !mask;
    let (first, last, usable) = match prefix {
        0..=30 => (network + 1, broadcast - 1, (1u64 << (32 - prefix)) - 2),
        31 => (network, broadcast, 2),
        _ => (network, network, 1),
    };
    Ok(Subnet {
        input: text.to_string(),
        network: Ipv4Addr::from(network),
        broadcast: Ipv4Addr::from(broadcast),
        first_host: Ipv4Addr::from(first),
        last_host: Ipv4Addr::from(last),
        usable_hosts: usable,
        prefix,
    })
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if args.is_empty() || args.len() > MAX_NETWORKS {
        return Err(format!("{USAGE} (1 to {MAX_NETWORKS} networks)"));
    }
    let networks: Vec<Subnet> = args.iter().map(|arg| parse_cidr(arg)).collect::<Result<_, _>>()?;
    let records = networks.iter().map(|item| format!(
        "{{\"cidr\":\"{}\",\"prefix\":{},\"network\":\"{}\",\"broadcast\":\"{}\",\"first_host\":\"{}\",\"last_host\":\"{}\",\"usable_host_count\":{}}}",
        item.input, item.prefix, item.network, item.broadcast, item.first_host, item.last_host, item.usable_hosts
    )).collect::<Vec<_>>();
    println!("{{\"subnet_count\":{},\"subnets\":[{}]}}", records.len(), records.join(","));
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        process::exit(2);
    }
}
