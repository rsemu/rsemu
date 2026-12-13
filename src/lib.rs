//! The `rsemu` command-line emulator, browser frontend and C library.
//!
//! [`compose`] collects the boards, devices, CPU cores and host hooks enabled
//! by this build's Cargo features. [`build_info`] lists those features and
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
//! Older paths such as `rsemu::core` and `rsemu::cpu::arm` still resolve
//! during the transition. Use `rsemu_core` and `rsemu_cpu_arm` in new code.
//! The core supports `no_std` with `alloc`. To compose a catalog in that
//! environment, disable default features and select the desired boards.
#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

#[doc(inline)]
pub use crate::core::build::{VERSION, build_info};
#[doc(inline)]
pub use crate::machine::catalog::compose;

#[cfg(feature = "ffi")]
#[cfg_attr(docsrs, doc(cfg(feature = "ffi")))]
pub mod ffi;

#[cfg(feature = "wasm")]
#[cfg_attr(docsrs, doc(cfg(feature = "wasm")))]
pub mod wasm;

// Compatibility paths for users moving from 0.0.33 and earlier. Keep the
// original feature gates until these paths are retired (split design §8.3).
#[doc(hidden)]
pub mod bus;
#[doc(hidden)]
pub mod core;
#[doc(hidden)]
pub mod cpu;
#[doc(hidden)]
pub mod dev;
#[doc(hidden)]
pub mod host;
#[doc(hidden)]
pub mod machine;

#[cfg(all(feature = "accel-kvm", target_os = "linux", target_arch = "x86_64"))]
#[doc(hidden)]
pub use rsemu_accel as accel;
#[doc(hidden)]
pub use rsemu_core::{Error, Result};
#[cfg(feature = "float")]
#[doc(hidden)]
pub use rsemu_float as float;
#[cfg(feature = "fw-pcbios")]
#[doc(hidden)]
pub use rsemu_fw_pcbios as fw;
#[cfg(feature = "ir")]
#[doc(hidden)]
pub use rsemu_ir as ir;
#[cfg(feature = "jit")]
#[doc(hidden)]
pub use rsemu_jit as jit;
#[cfg(feature = "usermode")]
#[doc(hidden)]
pub use rsemu_usermode as usermode;
