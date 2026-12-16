// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! BlueJS: BlueIce's own JavaScript engine
//! (`development/browser_core/phase-13-bluejs-engine/PLAN.md`).
//!
//! The front end tokenizes/parses the Phase 2 language subset into an
//! AST. The runtime-storage slices add [`Value`] and [`Heap`]: ordinary
//! objects and sparse arrays with stable handles, explicit roots, prototype
//! lookup, and a two-generation collector. [`compile`] and [`Vm`] execute
//! the first subset via operand-stack bytecode: primitive expressions,
//! bindings, control flow, ordinary objects and array literals/indexing.
//! Arrays preserve holes and enforce length growth/truncation. Native calls,
//! boxed Strings and a growing String library execute via bytecode; user
//! functions/closures, remaining builtins and browser integration remain.
//! The ECMAScript 2026 track adds lexical TDZ, radix/separator Number
//! literals and short-circuit/newline grammar corrections. It is not yet
//! a complete edition 17 implementation. [`JsString`] preserves UTF-16
//! code units, including lone surrogates, in values and property keys.
//!
//! ```
//! use blueice_bluejs::{compile, parse, Value, Vm};
//!
//! let program = parse("let a=[1,2,3,4,5]; let sum=0; for(let i=0;i<a.length;i++){sum+=a[i];} sum").unwrap();
//! let code = compile(&program)?;
//! assert_eq!(Vm::default().execute(&code)?, Value::Number(15.0));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Objects held across allocating calls must be rooted or reachable
//! from a root. The heap's public API includes collection so this
//! contract is testable independently of the interpreter or browser host:
//!
//! ```
//! use blueice_bluejs::{Heap, Value};
//!
//! let mut heap = Heap::default();
//! let global = heap.alloc_object(None)?;
//! let root = heap.root(global)?;
//! let object = heap.alloc_object(None)?;
//! heap.set(global, "widget", Value::Object(object))?;
//! heap.set(object, "label", Value::String("BlueIce".into()))?;
//! heap.collect_minor();
//! assert_eq!(heap.get(object, "label")?, Value::String("BlueIce".into()));
//! heap.unroot(root)?;
//! heap.collect_major();
//! assert!(!heap.contains(object));
//! # Ok::<(), blueice_bluejs::HeapError>(())
//! ```

mod analysis;
mod ast;
mod batch;
mod bytecode;
mod compiler;
pub mod diagnostics;
mod heap;
mod intl;
mod native;
mod page_runtime;
mod parser;
mod primitive;
mod program_abi;
mod program_debug;
mod prop_map;
mod property;
mod regex_backrefs;
mod regex_canonicalize;
mod regex_escapes;
mod regex_group_names;
#[doc(hidden)]
pub mod regex_worker;
mod regexp;
mod slot_map;
mod source_encoding;
mod string;
mod token;
mod value;
mod vm;

pub use analysis::{
    analyze, analyze_program, CapabilitySummary, CapabilityUse, ScriptCapability,
    ScriptGatekeeperHook,
};
pub use ast::*;
pub use batch::{run_batch, BatchResult, BatchSession};
pub use bytecode::{Bytecode, Instruction, Opcode, MAY_USE_INLINE_CACHE};
pub use compiler::{
    compile, compile_module, compile_module_with_limit, compile_module_with_limits,
    compile_with_limit, compile_with_limits, validate_private_early_errors, CompileError,
    CompileLimits,
};
pub use heap::{Heap, HeapConfig, HeapError, HeapStats, RootId};
pub use page_runtime::{
    BlueJsHostBindingRegistrar, BlueJsPageDebuggerExecutionState, BlueJsPageDebuggerFrame,
    BlueJsPageDebuggerLinkedExecutionState, BlueJsPageDebuggerLinkedFrame,
    BlueJsPageDebuggerNestedExecutionState, BlueJsPageDebuggerValueTarget, BlueJsPageOrigin,
    BlueJsPageRealmStats, BlueJsPageRuntime, BlueJsPageRuntimeConfig, BlueJsPageRuntimeError,
    BLUEJS_PAGE_RUNTIME_ABI_V1,
};
pub(crate) use parser::parse_eval;
pub use parser::{
    parse, parse_module, parse_module_with_debug_spans, parse_module_with_diagnostic_node_spans,
    parse_module_with_edition, parse_with_debug_spans, parse_with_diagnostic_node_spans,
    parse_with_diagnostic_spans, parse_with_edition, parse_with_top_level_spans, ParseError,
    ParsedDiagnosticSpan, ParsedIdentifierSpan, ParsedStatementSpan, SyntaxEdition,
};
pub use program_abi::{BlueJsProgramV1, BLUEJS_PROGRAM_ABI_V1};
pub use program_debug::{
    BlueJsAstNodeId, BlueJsAstNodeInfo, BlueJsAstNodeKind, BlueJsCodeUnitId, BlueJsCodeUnitInfo,
    BlueJsCompiledProgram, BlueJsProgramDebugError, BlueJsProgramGeneration, BlueJsProgramHandle,
    BlueJsProgramRegistry, BlueJsSafePoint, BlueJsSourceIdentity, BLUEJS_PROGRAM_DEBUG_ABI_V1,
};
pub use property::{JsSymbol, PropertyDescriptor, PropertyName};
pub use string::JsString;
pub use value::{ObjectId, Value};
pub use vm::{
    BlueJsAnimationFrameRun, BlueJsTaskTurn, BlueJsTimerRun, HostAsyncFunction,
    HostAsyncObjectMethod, HostConsoleBatch, HostConsoleRecord, HostDragEventData,
    HostDragEventKind, HostDragEventOutcome, HostDragImage, HostDragItem, HostFileData,
    HostFileSelectionEvent, HostFunction, HostFunctionError, HostInputFilesReader,
    HostInputFilesUpdate, HostObject, HostObjectFactory, HostObjectFamily, HostObjectKey,
    HostObjectMethod, HostObjectPairMethod, HostObjectUrls, HostPromiseCompletion,
    HostPromiseToken, HostSchedulingUsage, HostTaskSource, HostValue, RuntimeError, Vm, VmConfig,
    VmDebuggerExecutionState, VmDebuggerInspection, VmDebuggerLinkedPauseTarget,
    VmDebuggerNestedExecutionState, VmDebuggerOutput, VmDebuggerScopeEntry, VmDebuggerStackFrame,
    VmDebuggerStackSnapshot, VmDebuggerThrowSite, VmDebuggerValuePreview,
    MAX_HOST_ANIMATION_FRAME_CALLBACKS, MAX_HOST_CONSOLE_BYTES, MAX_HOST_CONSOLE_GROUP_DEPTH,
    MAX_HOST_CONSOLE_LABELS, MAX_HOST_CONSOLE_LABEL_BYTES, MAX_HOST_CONSOLE_MESSAGE_BYTES,
    MAX_HOST_CONSOLE_RECORDS, MAX_HOST_SCHEDULING_BYTES, MAX_HOST_TIMERS_PER_REALM,
    MAX_PENDING_BROWSER_TASKS, MAX_PENDING_HOST_MICROTASKS, MAX_PENDING_HOST_REACTIONS,
    MAX_PENDING_HOST_TIMERS, VM_DEBUGGER_MAX_SCOPE_ENTRIES, VM_DEBUGGER_MAX_STACK_FRAMES,
    VM_DEBUGGER_MAX_VALUE_PAYLOAD_BYTES,
};
