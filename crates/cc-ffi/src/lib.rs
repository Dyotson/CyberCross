//! The C interface of the CyberCross core, `cybercross_core.h`.
//!
//! The library is `cybercross_core` (`cybercross_core.dll`, `libcybercross_core.dylib` or
//! `libcybercross_core.so`). The exported functions are in [`exports`]; each calls the same
//! method of a [`Shell`], which wraps one [`cc_runtime::Client`] and implements the
//! conventions of the header once: strings, no-ops before `cc_init`, panics turned into
//! `CC_ERR_INTERNAL`. [`strings`] holds the pointer handling.
//!
//! This is the only crate of the project that allows `unsafe` code. Each unsafe block does
//! one pointer operation and says what the caller must guarantee.

#![allow(unsafe_code)]

pub mod exports;
pub mod shell;
pub mod strings;

pub use exports::*;
pub use shell::Shell;
