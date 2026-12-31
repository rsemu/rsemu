//! The machine catalog and snapshot migrations for this frontend build.
//!
//! [`crate::compose`] constructs the complete [`Catalog`](rsemu_core::machine::Catalog).
//! See [`rsemu_core::machine`] for the machine language, builder and runtime.

pub mod catalog;
mod migrate;
pub mod projection;

pub use migrate::default_migrations;

/// Slots the CLI and WebAssembly frontend bind to an empty image when
/// a machine declares them and the caller supplied no medium.
///
/// For removable media this means an empty drive or socket. Block devices
/// can supply their own blank capacity, NOR banks start erased and an
/// absent initrd leaves just the kernel. On Alphard either a flash dump
/// or a map card's LOADING.KWI is enough to boot.
pub const EMPTY_WHEN_UNBOUND: &[&str] = &[
    "flash0", "flash1", "initrd", "disk", "hd0", "hd1", "scsi0", "floppy", "floppy2", "vgabios",
    "nvme0", "df0", "ext", "cd0", "cdrom", "flash", "kwi",
];
