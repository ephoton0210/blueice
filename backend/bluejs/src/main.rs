// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! BlueJS's standalone shell: `bluejs` opens a line REPL and
//! `bluejs script.js` executes a file in one persistent realm.

use blueice_bluejs::{run_batch, BatchSession};
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

fn execute_batch(source: &str, stdout_only: bool) -> Result<(), String> {
    let result = run_batch(source)?;
    for line in result.output {
        println!("{line}");
    }
    if !stdout_only {
        println!("{}", result.completion);
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let (path, stdout_only) = match args.as_slice() {
        [path] => (Some(path.as_str()), false),
        [flag, path] if flag == "--stdout-only" => (Some(path.as_str()), true),
        [] => (None, false),
        _ => {
            eprintln!("usage: bluejs [--stdout-only] [script.js]");
            return ExitCode::from(2);
        }
    };
    if let Some(path) = path {
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("bluejs: cannot read {path}: {error}");
                return ExitCode::from(1);
            }
        };
        return match execute_batch(&source, stdout_only) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("bluejs: {error}");
                ExitCode::from(1)
            }
        };
    }

    let mut session = match BatchSession::new() {
        Ok(session) => session,
        Err(error) => {
            eprintln!("bluejs: {error}");
            return ExitCode::FAILURE;
        }
    };
    let stdin = io::stdin();
    let mut stdin = stdin.lock();
    let mut stdout = io::stdout();
    loop {
        if write!(stdout, "> ").and_then(|()| stdout.flush()).is_err() {
            return ExitCode::from(1);
        }
        let mut source = String::new();
        match stdin.read_line(&mut source) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("bluejs: failed to read stdin: {error}");
                return ExitCode::from(1);
            }
        }
        if source.trim().is_empty() {
            continue;
        }
        match session.run(&source) {
            Ok(result) => {
                for line in result.output {
                    println!("{line}");
                }
                println!("{}", result.completion);
            }
            Err(error) => eprintln!("bluejs: {error}"),
        }
    }
    ExitCode::SUCCESS
}
