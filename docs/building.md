# Building, testing and embedding

The short version is in the top-level [`README.md`](../README.md#build). This
page has the rest: the gate script, fuzzing, the WebAssembly module, the C ABI,
and what the crate depends on.

## The gate script, fuzzing, WebAssembly and the C ABI

`scripts/check.sh` is the whole CI workflow as one command, so "I ran the
tests" and "CI is green" stop being different claims. It prints one marked
summary at the end and exits non-zero if any stage failed; `--list` names the
stages and any of them runs alone.

The separate [fuzz package](../fuzz/README.md) exercises the composed
catalog with `machine_mmio`, `machine_snapshot` and `state_migration`.
Run the other targets from the crates that own them. The fuzz index
links to each package and its corpus.

WebAssembly — no `wasm-bindgen`; the module is instantiated directly and
strings cross as a pointer/length pair read from exported memory:

```sh
# the minimal module: the ABI boundary and nothing else
cargo rustc --crate-type cdylib --target wasm32-unknown-unknown \
    --no-default-features --features wasm --release

# the demo the browser page runs — adds the machines it offers
cargo rustc --crate-type cdylib --target wasm32-unknown-unknown \
    --no-default-features --features demo --release
cp target/wasm32-unknown-unknown/release/rsemu.wasm web/public/
cd web && npm ci && npm run build && python3 -m http.server -d dist 8080
```

The C ABI lets an application build a machine, advance its virtual clock,
read and write memory, take snapshots and compare state hashes. Choose
the static or shared library build.

```sh
cargo rustc --lib --release --features ffi --crate-type staticlib
cargo rustc --lib --release --features ffi --crate-type cdylib
```

Use `rsemu_machine_run_ns(vm, duration)` for a relative interval. For
repeatable checkpoints, call `rsemu_machine_run_until_ns(vm, 1000000)`,
save, then call `rsemu_machine_run_until_ns(vm, 2000000)` after loading.
Absolute times avoid rounding each interval separately. A deadline in
the past leaves the machine unchanged.

To size a snapshot, call `rsemu_machine_save` with a null output pointer
and a length initialized to zero. It returns `RSEMU_BUFFER_TOO_SMALL`
and writes the required length. Keep the machine stopped while allocating
the buffer and retrying. A short buffer stays untouched.

The [C header](../include/rsemu.h) mirrors the one in
[rsemu-ffi](https://github.com/rsemu/rsemu-ffi). Run
`RSEMU_UPDATE_HEADER=1 cargo test --features ffi header` inside that
repository and copy the generated header here when the ABI changes.

See [`web/README.md`](../web/README.md). MSRV is 1.95, pinned by a CI job so it
stays a checked claim.

## Built on

The CLI composes independently released [family crates](README.md).
For local changes across several repositories, follow the
[rsemu-dev setup](https://github.com/rsemu/rsemu-dev). See the
[embedding example](../README.md#embedding-in-rust) to use a single board
without the CLI.

The baseline `cargo tree --no-default-features --features std` contains
only `rsemu` packages. Default features enable the CLI and a full set
of components. See `cargo tree --all-features` for the dependencies on
your target. [The dependency check](../scripts/deps-policy.sh) verifies
the baseline and the permitted direct dependencies.

The dependency policy lists `purecrypto` for **disk and snapshot encryption**,
and for that it is still a seam and not a dependency: `rsemu-core/src/state.rs`
carries the integrity and encryption fields in the container header and says, at
the point where the encrypted path would be, that this build does not implement
it. What actually links the crate is `dev-atecc` — a **Microchip ATECC508A/608**
crypto authentication chip on I²C or on a single wire — which needs SHA-256,
HMAC, AES-128 and P-256 to answer its own command set honestly — and
`dev-optiga`, the **Infineon OPTIGA Trust M**, which adds SHA-384/512, AES-CCM
and CMAC from the same allocation-free modules, and `dev-tropic01`, Tropic
Square's **TROPIC01** on SPI, which adds X25519, Ed25519, AES-256-GCM and KMAC.
Every "random" byte and every generated key on those parts comes from the
board's `seed`, so two runs deal the same keys and hash the same.

[`noroi`](https://github.com/KarpelesLab/noroi) is *not* among them. It was
listed here for a monitor TUI that has not been built and is not planned: the
commands such a UI would carry already answer over GDB's `monitor`, and noroi's
`std` layer is Linux-only by construction, so it could not be in the
`--all-features` build our macOS and Windows jobs test. The reasoning is in
[`rsemu-core/docs/system/debug-protocols.md`](https://github.com/rsemu/rsemu-core/blob/master/docs/system/debug-protocols.md).
