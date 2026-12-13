//! The machine catalog and snapshot migrations for this frontend build.
//!
//! [`crate::compose`] constructs the complete [`Catalog`](rsemu_core::machine::Catalog).
//! See [`rsemu_core::machine`] for the machine language, builder and runtime.

pub mod catalog;
mod migrate;

pub use migrate::default_migrations;
