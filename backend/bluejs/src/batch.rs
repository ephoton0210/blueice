// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The reusable implementation behind `bluejs script.js` and MCP's
//! `bluejs_run` adapter. Keeping it here means those surfaces cannot drift
//! into two subtly different evaluators.

use crate::{compile, parse, HostFunctionError, HostValue, Vm, VmConfig};
use std::cell::RefCell;
use std::rc::Rc;

const CONSOLE_BOOTSTRAP: &str = r#"
    ((write, stringify) => {
        const log = (...values) => write(values.map(value => stringify(value)).join(" "));
        globalThis.console = { log, warn: log, error: log };
    })(__blueiceWriteConsole, String);
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchResult {
    pub output: Vec<String>,
    pub completion: String,
}

#[derive(Default)]
struct ConsoleOutput {
    lines: Vec<String>,
    bytes: usize,
}

/// One standalone BlueJS realm with console capture.
pub struct BatchSession {
    vm: Vm,
    output: Rc<RefCell<ConsoleOutput>>,
}

impl BatchSession {
    pub fn new() -> Result<Self, String> {
        let config = VmConfig::default();
        let mut vm = Vm::new(config).map_err(|error| error.to_string())?;
        let output = Rc::new(RefCell::new(ConsoleOutput::default()));
        let console = Rc::clone(&output);
        vm.install_host_function("__blueiceWriteConsole", 1, move |args: &[HostValue]| {
            let [HostValue::String(text)] = args else {
                return Err(HostFunctionError::new("console expects one string"));
            };
            let line = String::from_utf16_lossy(text.as_code_units());
            let mut output = console.borrow_mut();
            let bytes = output.bytes.saturating_add(line.len()).saturating_add(1);
            if bytes > 1024 * 1024 {
                return Err(HostFunctionError::new("console output limit exceeded"));
            }
            output.bytes = bytes;
            output.lines.push(line);
            Ok(HostValue::Undefined)
        })
        .map_err(|error| error.to_string())?;
        let mut session = Self { vm, output };
        session.run(CONSOLE_BOOTSTRAP)?;
        Ok(session)
    }

    pub fn run(&mut self, source: &str) -> Result<BatchResult, String> {
        *self.output.borrow_mut() = ConsoleOutput::default();
        let syntax = parse(source).map_err(|error| error.message)?;
        let bytecode = compile(&syntax).map_err(|error| error.to_string())?;
        let value = self
            .vm
            .execute_script(&bytecode)
            .map_err(|error| error.to_string())?;
        let completion = self.vm.format_batch_completion(&value);
        let output = std::mem::take(&mut *self.output.borrow_mut()).lines;
        Ok(BatchResult { output, completion })
    }
}

pub fn run_batch(source: &str) -> Result<BatchResult, String> {
    BatchSession::new()?.run(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_result_matches_the_shells_console_then_completion_contract() {
        assert_eq!(
            run_batch("console.log('hello'); 2 + 3;").unwrap(),
            BatchResult {
                output: vec!["hello".to_string()],
                completion: "5".to_string()
            }
        );
    }
}
