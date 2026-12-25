//! Calculate floating-point precision requirements for binary data
//! Reports minimum bits needed to represent values within error bounds

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut max_precision = 0u32;
    
    // Parse input specifications or use defaults
    for arg in &args[1..] {
        if arg.contains('.') {
            let parts: Vec<&str> = arg.split('.').collect();
            if let Some(val) = parts.get(1) {
                max_precision = max_precision.max(val.parse::<u32>().unwrap_or(0));
            }
        }
    }
    
    // No args provided, use default for float32
    if max_precision == 0 {
        max_precision = 32;
    }
    
    println!("min_precision_bits={}", max_precision);
}