// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! VM construction and public realm-execution entry points.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::{Bytecode, Heap, HeapError, ImportPhase, Value};

use super::{
    test262_agents, AgentSymbolRegistry, MembraneMap, ModuleRegistry, RuntimeError, ScriptTime, Vm,
    VmConfig,
};

impl Default for Vm {
    fn default() -> Self {
        Self::new(VmConfig::default()).expect("default VM configuration is valid")
    }
}

impl Vm {
    /// Creates an isolated VM and its rooted object/array prototypes.
    /// The heap budget must accommodate both prototype records.
    pub fn new(config: VmConfig) -> Result<Self, HeapError> {
        let mut heap = Heap::new(config.heap)?;
        let object_prototype = heap
            .alloc_object(None)
            .expect("validated heap configuration reserves the first object");
        // Permanent root, released with the heap. Builtin properties and
        // callable methods are installed lazily by string_intrinsics.
        heap.root(object_prototype)?;
        let array_prototype = heap.alloc_array(0, Some(object_prototype))?;
        heap.root(array_prototype)?;
        Ok(Self {
            config,
            heap,
            eager_root_collection: true,
            object_prototype,
            array_prototype,
            has_own_property_installed: false,
            property_is_enumerable_installed: false,
            string_intrinsics: None,
            function_intrinsic_prototype: None,
            typed_array_intrinsics: None,
            regexp_legacy: crate::regexp::LegacyStatics::default(),
            result_root: None,
            debugger_continuation: None,
            debugger_module_pause_request: None,
            debugger_module_continuation: None,
            debugger_nested_pause_request: None,
            debugger_nested_continuation: None,
            debugger_nested_intermediate_continuation: None,
            debugger_nested_intermediate_active: false,
            debugger_nested_parent_execution: None,
            debugger_nested_direct_call: false,
            debugger_nested_direct_caller_generation: None,
            next_debugger_frame_serial: 1,
            pending_throw_site: None,
            uncaught_throw_site: None,
            active_diagnostic_frame: None,
            pending_diagnostic_origin: None,
            uncaught_diagnostic_origin: None,
            active_diagnostic_bytes: Rc::default(),
            promise_origin_override: None,
            promise_origin_override_storage: None,
            promise_thunk_origins: Default::default(),
            throw_epoch: 0,
            stack: Vec::new(),
            bindings: Vec::new(),
            saved_caller_frames: Vec::new(),
            binding_name_bytes: Default::default(),
            binding_metadata: Default::default(),
            completion: Value::Undefined,
            completion_empty: true,
            active_scopes: Vec::new(),
            active_scope_slots: Vec::new(),
            with_objects: Vec::new(),
            pending_completions: Vec::new(),
            pending_tail_call: None,
            parameter_eval_env: None,
            completion_saves: Vec::new(),
            remaining_instructions: 0,
            script_time: ScriptTime::default(),
            script_time_reports: Vec::new(),
            cells: Default::default(),
            module_registry: ModuleRegistry::default(),
            json_module_sources: Default::default(),
            text_module_sources: Default::default(),
            bytes_module_sources: Default::default(),
            dynamic_module_sources: Default::default(),
            module_source_registry: Default::default(),
            module_source_cache: Default::default(),
            module_source_roots: Default::default(),
            module_import_meta: Default::default(),
            module_import_meta_roots: Default::default(),
            abstract_module_source_prototype: None,
            host_module_source_prototype: None,
            last_module_namespace: None,
            last_module_namespace_root: None,
            module_namespace_cache: Default::default(),
            module_namespace_roots: Default::default(),
            deferred_namespaces: Default::default(),
            module_deferred_namespace_cache: Default::default(),
            module_deferred_namespace_roots: Default::default(),
            next_namespace_epoch: 1,
            namespace_transaction_depth: 0,
            module_graph: None,
            evaluating_linked: None,
            nested_module_roots: super::ModuleRoots::default(),
            deferred_import_waiters: Default::default(),
            module_continuations: Default::default(),
            next_module_continuation: 0,
            async_continuations: Default::default(),
            next_async_continuation: 0,
            module_pending_dependencies: Default::default(),
            module_async_parents: Default::default(),
            module_import_waiters: Default::default(),
            active_module_name: None,
            module_closure_referrers: Default::default(),
            pending_module_referrers: Rc::new(std::cell::Cell::new(0)),
            module_execution_depth: 0,
            module_error_origins: Vec::new(),
            dynamic_eval_bindings: HashMap::new(),
            eval_dynamic_slots: HashMap::new(),
            dynamic_eval_outer_bindings: Vec::new(),
            this: Value::Undefined,
            arguments: Vec::new(),
            callee: Value::Undefined,
            strict: false,
            call_depth: 0,
            top_level_module: false,
            globals: Default::default(),
            host_functions: Default::default(),
            host_promises: super::host_promises::HostPromiseState::default(),
            next_host_native_gc_bytes: super::MAX_HOST_SCHEDULING_BYTES / 4,
            next_host_heap_gc_bytes: config.heap.max_heap_bytes / 2,
            host_console: None,
            host_error_reporting: None,
            host_rejections: None,
            host_object_factories: Default::default(),
            host_object_methods: Default::default(),
            host_object_pair_methods: Default::default(),
            host_object_families: Default::default(),
            event_time_origin: std::time::Instant::now(),
            host_file_inputs: Default::default(),
            host_object_urls: None,
            host_click_listeners: Default::default(),
            next_host_listener_serial: 0,
            active_host_click_event: None,
            host_timers: super::timer_registration::HostTimerTable::default(),
            host_timer_next_id: 1,
            host_timer_clock_ms: 0,
            host_timer_clock: None,
            host_timer_nesting: 0,
            host_animation_frames: Vec::new(),
            host_animation_frame_next_id: 1,
            host_animation_frame_timestamp_ms: 0.0,
            active_host_drag_event: None,
            global_bindings: Default::default(),
            reserved_global_binding_slots: 0,
            symbol_registry: Rc::new(RefCell::new(AgentSymbolRegistry::default())),
            intl_legacy_constructed_symbol: None,
            script_global_slots: HashMap::new(),
            variable_scope: 0,
            variable_scope_lexicals: Vec::new(),
            iterator_prototype: None,
            regexp_iterator_prototype: None,
            templates: HashMap::new(),
            new_target: Value::Undefined,
            new_target_allowed: false,
            home_object: None,
            class_field_initializer: false,
            iterator_base: None,
            iterator_helpers_installed: Default::default(),
            iterator_wrapper_prototype: None,
            iterator_helper_prototype: None,
            array_iterator_prototype: None,
            map_iterator_prototype: None,
            set_iterator_prototype: None,
            generator_function_prototype: None,
            generator_prototype: None,
            async_iterator_base: None,
            async_generator_prototype: None,
            async_generator_function_prototype: None,
            async_function_prototype: None,
            promise_prototype: None,
            date_prototype: None,
            map_prototype: None,
            set_prototype: None,
            weak_map_prototype: None,
            weak_set_prototype: None,
            weak_ref_prototype: None,
            finalization_registry_prototype: None,
            disposable_stack_prototype: None,
            async_disposable_stack_prototype: None,
            async_dispose_helper: None,
            disposable_stacks: Default::default(),
            async_disposable_stacks: Default::default(),
            disposables: Default::default(),
            dispose_marks: Default::default(),
            kept_weak_objects: Default::default(),
            promises: Default::default(),
            preserve_promise_table_capacity: false,
            promise_jobs: Default::default(),
            bounded_host_microtask_checkpoints: false,
            document_policy_ready: false,
            host_event_microtask_jobs: None,
            host_scheduling: None,
            active_scheduling_bytes: 0,
            displaced_execution_bytes: Rc::default(),
            displaced_execution_control_bytes: Rc::default(),
            linked_module_cell_bytes: Rc::default(),
            last_execution_payload_bytes: 0,
            browser_tasks: super::browser_task_storage::BrowserTaskQueue::default(),
            host_finalization_tasks: super::host_finalization::HostFinalizationQueue::default(),
            active_finalization_registry: None,
            next_host_task_source: 0,
            next_standalone_task_serial: 0,
            async_frame_roots: Vec::new(),
            realm_call_roots: None,
            gc_trace_cache: Default::default(),
            realm_collection_cache: None,
            test262_done: None,
            test262_agent_host: None,
            test262_agent_control: None,
            test262_async_waits: std::sync::Arc::new(test262_agents::Test262AsyncWaits::new()),
            test262_realms: MembraneMap::default(),
            test262_foreign_values: MembraneMap::default(),
            test262_foreign_buffer_mirrors: MembraneMap::default(),
            construct_completion_check_failed: false,
            acting_realm: None,
            test262_reverse_values: MembraneMap::default(),
            shadow_realm_prototype: None,
            shadow_realms: MembraneMap::default(),
            shadow_realm_by_heap: MembraneMap::default(),
            shadow_wrapped_functions: MembraneMap::default(),
            throw_type_error: None,
            legacy_function_getters: None,
            call_stack: Vec::new(),
            active_generator_delegations: Default::default(),
            inherited_with_depth: 0,
            joining: Default::default(),
            realm_home: None,
        })
    }

    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    /// Lets a long-lived, standalone realm reclaim its local heap when an
    /// allocation reaches the existing collection thresholds. Result roots
    /// and job checkpoints still end at their usual boundaries. Realms with
    /// shared scheduling or cross-realm references also collect at root turns.
    pub fn use_pressure_based_root_collection(&mut self) {
        self.eager_root_collection = false;
    }

    /// Executes only bytecode produced by [`crate::compile`] with fresh
    /// bindings. A returned object and its reachable graph stay alive until
    /// the next execute (including a failing execute), or until this VM is
    /// dropped. Both success and error paths release temporary runtime roots.
    pub fn execute(&mut self, code: &Bytecode) -> Result<Value, RuntimeError> {
        self.execute_with_global_bindings(code, false, false)
    }

    /// Executes a classic script in this realm and publishes successful
    /// top-level `var` and function declarations on `globalThis` for a later
    /// classic script. Lexical bindings retain their script-local boundary.
    pub fn execute_script(&mut self, code: &Bytecode) -> Result<Value, RuntimeError> {
        self.execute_with_global_bindings(code, true, false)
    }

    /// Evaluates one dependency-free module. Its declarations are scoped to
    /// this evaluation and are never exposed as classic global properties.
    /// Use [`Vm::execute_module_graph`] when the code has import/export
    /// entries that need static linking.
    pub fn execute_module(&mut self, code: &Bytecode) -> Result<Value, RuntimeError> {
        self.execute_with_global_bindings(code, false, true)
    }

    /// Installs the bounded module-loader context used by dynamic `import()`
    /// from classic script code. The host supplies precompiled Module-goal
    /// bytecode and an opaque referrer key; BlueJS never reads module files
    /// itself.
    pub fn set_module_loader_context(
        &mut self,
        referrer: impl Into<String>,
        modules: HashMap<String, Bytecode>,
    ) {
        let _ = self.install_compiled_module_context(referrer.into(), modules);
    }

    /// Installs the host's canonical names for source-phase module records.
    /// These records produce Module Source Objects and must not be supplied as
    /// executable Source Text Module bytecode.
    pub fn set_module_source_loader_context(&mut self, sources: Vec<String>) {
        if let Some(sources) = self.install_module_source_names(sources) {
            self.module_source_registry = sources;
        }
    }

    /// Installs the host's raw JSON text for `type: "json"` module requests,
    /// keyed by resolved module name (the same resolution `set_module_loader_context`'s
    /// `modules` map keys use). `ensure_synthetic_module` (`vm/modules.rs`)
    /// parses and synthesizes a Synthetic Module Record from this text the
    /// first time each resolved path is actually requested.
    pub fn set_json_module_sources(&mut self, sources: HashMap<String, String>) {
        if let Some(sources) = self.install_module_source_data(sources) {
            self.json_module_sources = sources;
        }
    }

    /// Installs the host's text for `type: "text"` module requests, keyed by
    /// resolved module name. The host has already decoded the resource as
    /// UTF-8 (import-text's HostLoadImportedModule step); the module's
    /// `default` export is exactly this string.
    pub fn set_text_module_sources(&mut self, sources: HashMap<String, String>) {
        if let Some(sources) = self.install_module_source_data(sources) {
            self.text_module_sources = sources;
        }
    }

    /// Installs the host's raw bytes for `type: "bytes"` module requests,
    /// keyed by resolved module name. The module's `default` export is a
    /// `Uint8Array` over an immutable `ArrayBuffer` holding these bytes.
    pub fn set_bytes_module_sources(&mut self, sources: HashMap<String, Vec<u8>>) {
        if let Some(sources) = self.install_module_source_data(sources) {
            self.bytes_module_sources = sources;
        }
    }

    /// Installs the host's raw JavaScript text for modules it did not
    /// pre-compile into `set_module_loader_context`'s `modules` map, keyed
    /// by resolved module name. `ensure_dynamic_module_compiled`
    /// (`vm/modules.rs`) parses and compiles this text on demand, only when
    /// a dynamic import actually resolves to a path not already present in
    /// the registry -- so a module invalid *only as a module* (but valid,
    /// and reachable only, as something a dynamic import happens to target)
    /// fails lazily as that import's own promise rejection, rather than
    /// eagerly before any code has even run.
    pub fn set_dynamic_module_sources(&mut self, sources: HashMap<String, String>) {
        if let Some(sources) = self.install_module_source_data(sources) {
            self.dynamic_module_sources = sources;
        }
    }

    /// Links and synchronously evaluates one static module graph.
    ///
    /// Keys in `modules` are host-resolved module names. Relative requests
    /// are resolved against their referrer's slash-separated key, so callers
    /// normally use canonical paths such as `directory/entry.js`. This is a
    /// deliberately synchronous subset: dynamic import and top-level await
    /// remain outside this API, but normal static cycles and live bindings
    /// use the same instantiate-before-evaluate shape as Source Text Module
    /// Records.
    pub fn execute_module_graph(
        &mut self,
        entry: &str,
        modules: &HashMap<String, Bytecode>,
    ) -> Result<Value, RuntimeError> {
        self.ensure_no_debugger_continuation()?;
        self.pending_throw_site = None;
        self.uncaught_throw_site = None;
        self.active_diagnostic_frame = None;
        self.pending_diagnostic_origin = None;
        self.uncaught_diagnostic_origin = None;
        self.throw_epoch = 0;
        self.execute_module_graph_inner(entry, modules, true, false, ImportPhase::Evaluation)
    }
}
