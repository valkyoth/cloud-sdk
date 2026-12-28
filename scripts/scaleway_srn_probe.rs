//! Offline companion to check_scaleway_srn_patterns.py. Input is synthetic, never fetched.
#![forbid(unsafe_code)]

use cloud_sdk_scaleway::identity::Srn;
use std::io::{self, Read};
use std::process::ExitCode;

fn main() -> io::Result<ExitCode> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let mut input = String::new();
    io::stdin()
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut input)?;
    if input.is_empty() || input.len() > LIMIT {
        return Ok(ExitCode::FAILURE);
    }
    let mut checked = 0;
    let mut failures = 0;
    for value in input.lines() {
        checked += 1;
        match Srn::parse(value) {
            Ok(srn) if srn.as_str() == value && srn.partition().as_str() == "scw.eu" => {}
            _ => {
                eprintln!("No canonical SRN for locked pattern witness: {value}");
                failures += 1;
            }
        }
        let foreign = value.replacen(".scw.eu/", ".invalid/", 1);
        if Srn::parse(&foreign).is_ok() {
            eprintln!("Accepted unreviewed partition: {foreign}");
            failures += 1;
        }
    }
    if failures != 0 {
        return Ok(ExitCode::FAILURE);
    }
    println!("Srn::parse: {checked} round trips and {checked} partition rejections");
    Ok(ExitCode::SUCCESS)
}
