//! The `rsemu` command-line emulator, browser frontend and C library.
//!
//! [`compose`] collects the boards, devices, CPU cores and host hooks enabled
//! by this build's Cargo features. [`build_info()`] lists those features and
//! [`VERSION`] identifies the frontend release.
//!
//! ```
//! # fn main() -> rsemu_core::Result<()> {
//! let catalog = rsemu::compose()?;
//! for board in catalog.machines() {
//!     println!("{}", board.name);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # Embedding
//!
//! Depend on [`rsemu-core`](https://docs.rs/rsemu-core) for the framework and
//! add the family crates for the hardware you need. For example, enable
//! `machine-apple1` on [`rsemu-dev-apple`](https://docs.rs/rsemu-dev-apple)
//! and call `rsemu_dev_apple::register(&mut catalog)?` on a new
//! [`rsemu_core::machine::Catalog`]. The
//! [crate index](https://github.com/rsemu/rsemu/blob/master/docs/README.md)
//! lists the owners of other boards and devices.
//!
//! Use [`machine::catalog`] for individual lookups and
//! [`machine::default_migrations`] for this build's snapshot upgrades.
//! Get the host adapters and debugger maps from
//! [`Catalog::hooks`](rsemu_core::machine::Catalog::hooks).
//!
//! The core supports `no_std` with `alloc`. To compose a catalog in that
//! environment, disable default features and select the desired boards.
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

// These dependencies also support standalone Cargo features. A build can
// forward one without enabling any of its consumers (CLI, CPU or board).
// Keep the dependency explicit without introducing a Rust path for it.
#[cfg(all(feature = "accel-kvm", target_os = "linux", target_arch = "x86_64"))]
use rsemu_accel as _;
#[cfg(feature = "float")]
use rsemu_float as _;
#[cfg(feature = "fw-pcbios")]
use rsemu_fw_pcbios as _;
use rsemu_host as _;
#[cfg(feature = "ir")]
use rsemu_ir as _;
#[cfg(feature = "jit")]
use rsemu_jit as _;
#[cfg(feature = "usermode")]
use rsemu_usermode as _;

mod build_info;
pub mod machine;

#[doc(inline)]
pub use crate::build_info::{VERSION, build_info};
#[doc(inline)]
pub use crate::machine::catalog::compose;

#[cfg(feature = "ffi")]
#[cfg_attr(docsrs, doc(cfg(feature = "ffi")))]
pub mod ffi;

#[cfg(feature = "wasm")]
#[cfg_attr(docsrs, doc(cfg(feature = "wasm")))]
pub mod wasm;
