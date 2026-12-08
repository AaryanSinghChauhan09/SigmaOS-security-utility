#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-sechash — credential-hash audit for shadow-format files.
//!
//! Usage:
//!   sigmaos-sechash audit [FILE]     # default /etc/shadow
//!   sigmaos-sechash hist [FILE]
//!   sigmaos-sechash classify HASH    # classify one hash field
//!
//! Read-only. Env SIGMAOS_SHADOW overrides the default path.

use security_utility as lib;
use std::io::Read;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!("usage: sigmaos-sechash <audit|hist|classify> [FILE|HASH]");
    std::process::exit(2);
}

fn shadow_path(arg: Option<&String>) -> String {
    arg.cloned()
        .or_else(|| std::env::var("SIGMAOS_SHADOW").ok())
        .unwrap_or_else(|| "/etc/shadow".into())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "classify" => {
            let Some(hash) = args.get(2) else {
                usage();
            };
            let (alg, locked, no_pw) = lib::classify_hash(hash);
            println!("algorithm: {}", alg.label());
            println!("strength:  {}", alg.strength());
            println!("locked:    {locked}");
            println!("no-pass:   {no_pw}");
        }
        "hist" | "audit" => {
            let path = shadow_path(args.get(2));
            let mut buf = String::new();
            if let Err(e) = std::fs::File::open(&path).and_then(|mut f| f.read_to_string(&mut buf))
            {
                eprintln!("read {path}: {e}");
                return ExitCode::FAILURE;
            }
            let report = lib::audit(&buf);
            if args[1] == "hist" {
                for (alg, n) in &report.by_alg {
                    println!("{:<12} {}", alg.label(), n);
                }
            } else {
                println!("entries: {}", report.entries.len());
                println!("\nby algorithm:");
                for (alg, n) in &report.by_alg {
                    println!("  {:<12} {}", alg.label(), n);
                }
                if report.findings.is_empty() {
                    println!("\nno findings");
                } else {
                    println!("\nfindings:");
                    for f in &report.findings {
                        println!("  {:<16} {:<12} {}", f.user, f.alg.label(), f.reason);
                    }
                }
                if !report.findings.is_empty() {
                    return ExitCode::FAILURE;
                }
            }
        }
        _ => usage(),
    }
    ExitCode::SUCCESS
}
