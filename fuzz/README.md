# `rsemu` fuzz targets

`cargo-fuzz` targets for what only the composed library has: the migration
table every family contributes a step to, and whole boards out of
`machine::catalog`.

Every other target moved to the crate that owns what it drives when the
families split (`docs/split/design.md` §1.3, the `fuzz/` row), each crate with
its own detached `fuzz/` package, seed corpus and README:

| Crate | Targets |
|---|---|
| [`rsemu-core`](https://github.com/rsemu/rsemu-core/tree/master/fuzz) | `machine_parser` (the phase-2 gate), `state_decoder`, `state_roundtrip`, `record_log` |
| [`rsemu-usermode`](https://github.com/rsemu/rsemu-usermode/tree/master/fuzz) | `journal_log` |
| [`rsemu-float`](https://github.com/rsemu/rsemu-float/tree/master/fuzz) | `float_ops` |
| [`rsemu-ir`](https://github.com/rsemu/rsemu-ir/tree/master/fuzz) | `ir_verify` |
| [`rsemu-jit`](https://github.com/rsemu/rsemu-jit/tree/master/fuzz) | `jit_cache` |
| [`rsemu-cpu-arm`](https://github.com/rsemu/rsemu-cpu-arm/tree/master/fuzz) | `a64_lift` |
| [`rsemu-cpu-x86`](https://github.com/rsemu/rsemu-cpu-x86/tree/master/fuzz) | `x86_lift` |
| [`rsemu-cpu-riscv`](https://github.com/rsemu/rsemu-cpu-riscv/tree/master/fuzz) | `riscv_lift` |
| [`rsemu-dev-usb`](https://github.com/rsemu/rsemu-dev-usb/tree/master/fuzz) | `usb_ehci`, `usb_dwc2`, `usb_xhci`, `xhci_pci`, `usb_msd`, `usb_hub` |
| [`rsemu-dev-storage`](https://github.com/rsemu/rsemu-dev-storage/tree/master/fuzz) | `ahci_mmio`, `nvme_mmio`, `ncr5380_mmio`, `flash_cfi`, `blk_image`, `dfuse_image` |
| [`rsemu-dev-platform`](https://github.com/rsemu/rsemu-dev-platform/tree/master/fuzz) | `virtio_mmio`, `ne2000_ports` |
| [`rsemu-dev-pc`](https://github.com/rsemu/rsemu-dev-pc/tree/master/fuzz) | `q35_chipset`, `pc_apic` |
| [`rsemu-dev-mac`](https://github.com/rsemu/rsemu-dev-mac/tree/master/fuzz) | `mac_swim` |
| [`rsemu-dev-amiga`](https://github.com/rsemu/rsemu-dev-amiga/tree/master/fuzz) | `amiga_adf_track` |
| [`rsemu-host`](https://github.com/rsemu/rsemu-host/tree/master/fuzz) | `vnc_proto` |

This is a **separate crate, detached from the parent workspace** — `fuzz/Cargo.toml`
carries its own `[workspace]` line for exactly that reason. Nothing in the
repo root builds it, `cargo test` at the root does not run it, and
`libfuzzer-sys` never appears in `rsemu`'s dependency tree. It is the one place
in the repo where an external dependency is acceptable, on the same terms as
the sibling crates `compcol` and `purecrypto`: nothing here ships.

| Target            | What it drives                                     | Property |
|-------------------|----------------------------------------------------|----------|
| `state_migration` | `machine::default_migrations` — every class with an upgrade step this build ships (`flash.spinor`, `stm32.octospi`, `rcar.scif`, `cpu.arm`, `cpu.x86`, the SGX), then for the flash part the device `load` behind them | a step never panics on an old chunk; what it produces is loadable or refused, never half-applied |
| `machine_mmio`    | every non-RAM range of every address space of a whole board from `machine::catalog` (STM32 U5, F4 and WB, PC/AT, riscv-virt, Mac Plus, Amiga 500), with the machine run between accesses | never panics; a debug read leaves the machine's snapshot byte-identical; save, load, save is a round trip; a dropped machine is freed |
| `machine_snapshot` | a whole board from `machine::catalog` (NES, Game Boy, STM32 U5) loaded from its own snapshot with one device chunk doctored — a few bytes overwritten, sometimes the tail cut off — and then run; build with `-a`, because most of what a false snapshot does is an arithmetic overflow | `load` answers `Error::State` or yields a machine that runs, reads back through a debugger and saves; a board always takes its own baseline snapshot back |

This table is not the list of targets — `cargo +nightly fuzz list` is, and
`fuzz/Cargo.toml` says what each is for.

## Setup (one-time)

```sh
cargo install cargo-fuzz
rustup toolchain install nightly   # cargo-fuzz needs nightly for -Z flags
```

The repo pins stable in `rust-toolchain.toml`, so **every command below needs
an explicit `+nightly`**; the rustup proxy's `+toolchain` overrides the
toolchain file for the whole build.

## Running a target

From the repo root (cargo-fuzz finds `./fuzz` on its own):

```sh
cargo +nightly fuzz build
cargo +nightly fuzz list
mkdir -p /tmp/rsemu-corpus/state_migration
cargo +nightly fuzz run state_migration \
    /tmp/rsemu-corpus/state_migration fuzz/corpus/state_migration \
    -- -max_total_time=60
```

Runs pick up `fuzz/corpus/<target>/` by default. **That is the seed corpus and
it is committed**, so point the writable corpus somewhere else, as above, and
pass the seeds as a second, read-only input. libFuzzer writes new units to the
*first* corpus directory listed.

## Triaging a crash

`cargo fuzz` writes the failing input to `fuzz/artifacts/<target>/crash-<sha>`
and prints the reproduce command. Then:

```sh
cargo +nightly fuzz run  <target> fuzz/artifacts/<target>/crash-<sha>   # reproduce
cargo +nightly fuzz tmin <target> fuzz/artifacts/<target>/crash-<sha>   # minimize
cargo +nightly fuzz fmt  <target> fuzz/artifacts/<target>/crash-<sha>   # show the decoded input
```

`fmt` is the useful one for a target whose input is structured: it prints the
`Debug` of what the harness decoded rather than the raw bytes.

Then, in order:

1. **Decide whose bug it is.** A panic inside `rsemu` is a finding. A panic
   inside a `fuzz_targets/` frame is a harness bug — the input decoder running
   off the end of a short input is the classic one — and fixing the harness is
   not fixing the crash. A panic inside a **dependency** is the third case, and
   it is the awkward one: rsemu cannot fix it. Write it down — in
   `docs/upstream/` as a specification somebody can carry across, and in the
   fuzz README of the crate that owns the target — then find the narrowest
   gate in the *harness* that keeps the rest of the target running. A drift detector that
   is expected to be red detects nothing, which is exactly the trap this job
   fell into for a week.
   One harness bug has its own shape and is worth recognising on sight,
   because it is **intermittent**: an assertion about a *literal the harness
   made up*. `state_decoder` asserted that no chunk was named
   `/definitely/not/here`. libFuzzer traces comparison operands, `find`
   compares that literal against every chunk path, and the `CMP` mutator
   (`MS: 1 CMP- DE: "/definitely/not/here"-` in the log) pastes it into the
   input — which then holds a well-formed chunk of exactly that name. Whether
   a thirty-second smoke gets that far is luck, so the scheduled run was red
   one day in three with identical code. A sentinel a harness asserts on has
   to be *derived from the input* so that it cannot be in it; a constant is
   only a matter of time. `rsemu-core`'s
   `rsemu-core/fuzz/corpus/state_decoder/sentinel-path.snap` is the input that did it.
2. **Turn it into a unit test** in the module that owns the code, beside the
   rest of its tests (`CLAUDE.md`, Testing). The fuzz corpus is not a
   regression suite; a `#[test]` is.
3. **Commit the minimised input** as a corpus seed, so the mutator keeps that
   region of the input space warm.

A crash in a dependency that rsemu cannot fix is written up in
`docs/upstream/`; the one open today, `fstool`'s qcow2 writer under
`blk_image`, is in `rsemu-dev-storage`'s fuzz README.

## Adding a target

A target belongs to the crate that owns the code it drives; only one that
needs the composed catalog or the migration table goes here.

1. Write `fuzz_targets/<name>.rs`, modeled on the closest existing one.
2. Add a `[[bin]]` entry to `fuzz/Cargo.toml`.
3. Seed `corpus/<name>/` with inputs that are valid for whatever it parses.
   A target with no seeds spends its first CPU-hour rediscovering the file
   format.

## When CI runs this

Not on every commit. `.github/workflows/fuzz.yml` runs the sixty-second smoke
daily and on manual dispatch, because what that budget actually detects is a
target that stopped compiling against a changed API — a property of the tree
rather than of one commit. **Run it by hand from the Actions tab, or locally
with the command above, before merging a change to a fuzzed surface**: a
board's device set, a snapshot chunk, or a migration step. The daily run is
drift detection; the real campaign is still the command above with a longer
`-max_total_time`.
