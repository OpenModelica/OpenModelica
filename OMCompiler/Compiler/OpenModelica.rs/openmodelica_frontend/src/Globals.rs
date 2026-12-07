//! Typed global-root variables for the `openmodelica_frontend` crate.
//!
//! This file is **manually maintained**. It declares the `thread_local!`
//! statics for global roots whose value types are defined in this crate
//! (and therefore cannot be declared in `openmodelica_util::Globals` without
//! creating a circular dependency).
//!
//! See `openmodelica_util/src/Globals.rs` for the full design rationale.

#![allow(non_snake_case, non_upper_case_globals, clippy::type_complexity)]

use std::cell::RefCell;

// ── Thread-local roots (process-global by MetaModelica semantics) ─────────────

thread_local! {
    // Indices 10–12 — instNFInstCacheIndex / instNFNodeCacheIndex /
    // instNFLookupCacheIndex
    //
    // These NF caches store `NFInstNode.InstNode` values from
    // `openmodelica_nf_frontend` and are only accessed by `Script/NFApi.mo`.
    // They are declared in `openmodelica_backend_main::Globals` so that the old
    // frontend does not have to depend on the new-frontend crate.

    // Index 13 — builtinIndex
    //
    // The parsed builtin classes for each grammar.
    // Initialised by FBuiltin.mo; reset to nil() between runs.
    pub static builtinIndex: RefCell<metamodelica::List<(
        i32,
        (openmodelica_ast::Absyn::Program, metamodelica::List<metamodelica::Ref<openmodelica_frontend_types::SCode::Element>>),
    )>> = RefCell::new(metamodelica::nil());

    // Index 22 — inlineHashTable: moved to openmodelica_frontend_base::Globals
    // (its value type VarTransform.VariableReplacements lives in that crate now).

    // Index 32 — backendCevalInterface
    //
    // Function table populated by backend registration before any ceval-from-
    // backend operation (cevalCallFunction).
    //
    // A `todo!()` initializer is unsound here: a thread-local's lazy
    // initializer runs on the *first* `.with()` access, and registration
    // stores the table via `.with(|r| *r.borrow_mut() = ...)` — a write — so
    // the `todo!()` panicked before registration could store anything. Seed
    // with the generated `Default`, whose fields are placeholder closures that
    // panic only if *called* before registration. Registration overwrites
    // them, so the placeholders are never invoked in practice.
    pub static backendCevalInterface: RefCell<crate::BackendCevalInterface::BackendInterfaceFunctions> =
        RefCell::new(<crate::BackendCevalInterface::BackendInterfaceFunctions as ::std::default::Default>::default());

    // Index 37 — adjacencyIfCondCache: BackendDAEUtil.simplifyIfCondCached
    pub static adjacencyIfCondCache: RefCell<Option<crate::HashTableExpToExp::HashTable>> =
        const { RefCell::new(None) };
}
