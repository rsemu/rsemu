//! The register maps installed by the CPU families in this test build.

use rsemu_core::debug::Arch;
use rsemu_core::machine::Catalog;
use std::sync::LazyLock;

pub(super) fn arches() -> &'static [&'static Arch] {
    static CATALOG: LazyLock<Catalog> =
        LazyLock::new(|| rsemu::machine::catalog::compose().expect("the shipped catalog composes"));
    CATALOG.hooks().gdb_arches()
}
