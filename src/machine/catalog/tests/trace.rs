use rsemu_host::trace::{HOOKS, install_hooks};

#[test]
fn the_catalog_registers_a_trace_hook_for_each_enabled_backend() {
    let catalog = crate::compose().expect("the catalog composes");
    let mut registered: alloc::vec::Vec<_> =
        catalog.hooks().traces().iter().map(|h| h.name).collect();
    registered.sort_unstable();
    let expected: &[&str] = &[
        #[cfg(all(feature = "cpu-arm-a64-lift", feature = "jit"))]
        "cpu-arm-a64",
        #[cfg(feature = "cpu-m68k-lift")]
        "cpu-m68k",
        #[cfg(all(feature = "cpu-riscv-lift", feature = "jit"))]
        "cpu-riscv",
        #[cfg(all(feature = "cpu-x86-lift", feature = "jit"))]
        "cpu-x86",
    ];
    assert_eq!(registered, expected);
}

/// Installing twice files each hook once, so a second `collect` does not
/// write a family's rows twice over.
#[test]
fn installing_twice_files_each_hook_once() {
    let catalog = crate::compose().expect("the catalog composes");
    let hooks = catalog.hooks().traces();
    let mut options = catalog.build_options();
    install_hooks(&mut options, hooks).expect("installs");
    install_hooks(&mut options, hooks).expect("installs again");
    let installed = options
        .realize
        .hosts
        .get::<rsemu_core::hosts::Captured<rsemu_core::trace::cpu::TraceHook>>(
            rsemu_core::trace::cpu::KIND,
            HOOKS,
        )
        .expect("the right type")
        .map(|seen| seen.all().len())
        .unwrap_or(0);
    assert_eq!(installed, hooks.len());
}
