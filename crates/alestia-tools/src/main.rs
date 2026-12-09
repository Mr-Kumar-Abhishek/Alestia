#![forbid(unsafe_code)]
//! Offline CLI asset compilers and converters (`cmodfix`, `3dstocmod`, `cmodsphere`, `xyzv2bin`, `stardb`)
//! and headless catalog inspection tools for Alestia.

use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match alestia_tools::run_cli(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
