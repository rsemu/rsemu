# rsemu

[![CI](https://github.com/rsemu/rsemu/actions/workflows/ci.yml/badge.svg)](https://github.com/rsemu/rsemu/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rsemu.svg)](https://crates.io/crates/rsemu)
[![docs.rs](https://img.shields.io/docsrs/rsemu)](https://docs.rs/rsemu)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**A multiplatform emulator in pure Rust, built from the bottom up.**

rsemu is an emulator — the thing you point at a ROM or a disk image and run.
It is *built* on a generic framework, and that framework comes first: address
spaces, clock domains, wires, devices, buses and a translation IR, then CPU
cores, PCI, USB, storage and NICs on top of them, then machines described by a
config file rather than compiled in.

If you want a NES, you write a `.machine` file. If you want four heterogeneous
CPUs sharing one RAM region across three bus fabrics, you write a stranger
`.machine` file. Nothing in rsemu needs patching to allow either.

Starting low costs time before the first ROM boots. It buys what every emulator
that started at the top eventually wishes it had: one memory model, one clock,
one snapshot format, one debugger, shared by every machine ever added.

## Try it

```console
$ cargo run --features machine-apple1 -- run apple1
RSMON
>FF00
FF00: D8 A2 FF 9A A9 7F 8D 12
```

`rsemu machines` lists the machines your build has; `rsemu run <machine>
--media <slot>=<image>` runs one. No guest image is shipped — you bring your
own ROM, cartridge, kernel or disk.

When reporting a problem, include `rsemu --version` for the enabled
features and `rsemu --version --families` for the versions the build
actually uses. The family list comes from the catalog, including nested
registrations. These package versions are independent of each device's
snapshot format version.

## Inspecting device counters

```sh
rsemu run apple1 --headless --for 10ms --diagnostics 2>devices.log
```

The run writes one `path.name=value` line to stderr for each available
field at exit, including under `--quiet`. Guest output on stdout is
unchanged. The Apple 1's `wram.dirty_pages` counts RAM pages changed
since the dirty log was last cleared. The set of fields depends on the
devices and execution engines in the machine. Sampling requires no
trace hooks. A device may keep host counters across a snapshot restore.

For a time series, name each device and its virtual sampling interval.

```sh
rsemu run esp32 --media flash=board.bin --for 100ms \
  --sample-device boot 100us --sample-device cpu1 1ms 2>restart.log
```

This selects a headless run. The first sample comes from the starting
state, including any loaded snapshot. A final sample covers a partial
interval at the deadline. Each line starts with an exact clock reading,
such as `@0 boot.attempts=0`. Reuse the first word with `--until` or the
monitor's `until` command to inspect that instant again. Intervals are
rounded down once to clock ticks, so the last two samples can be less
than a nanosecond apart. Sampling leaves audio and serial drain times
unchanged. Shorter intervals increase the amount of output.

Use `--sample-changes` to print every field at the start and then only
new or changed values. Each comparison uses the previous sample of the
same device, including at the final deadline. If a field disappears,
it prints again when it returns. Changes that occur and reverse between
samples are invisible. Use one sampling option per device.

```sh
rsemu run esp32 --media flash=board.bin --for 100ms \
  --sample-changes boot 100us --sample-changes rtc 100us \
  --sample-device cpu1 1ms 2>restart.log
```

To save a snapshot on the second boot or the first loader failure, use
one `--stop-when` per condition. Quote shell operators such as `>`.

```sh
rsemu run esp32 --media flash=board.bin --for 100ms \
  --stop-when boot attempts '>=' 2 10us \
  --stop-when boot failures '>' 0 10us \
  --sample-changes rtc 1ms --save-state restart.state
```

The headless run checks the starting state after any snapshot restore,
each condition's own interval and the final deadline. The first match
wins. To catch a change from the starting value, use
`--stop-when dport app_releases changed 100us`. Equality (`==`, `!=`)
compares the field text before terminal escaping. Ordered comparisons (`<`, `<=`, `>`,
`>=`) accept unsigned decimal or hexadecimal numbers with a `0x` prefix.

The result on stderr names the matching field and exact clock, or says
that no condition matched by the deadline. Both are successful runs.
Samples and saved state include the actual stop time. A short pulse
between checks can be missed, so choose the interval accordingly.

To investigate repeated resets, start
`rsemu monitor esp32 --media flash=board.bin` with your flash image.
Take two samples at absolute times in the same session.

```text
until 10ms
time detail
diagnostics boot
diagnostics rtc
diagnostics dport
diagnostics cpu0
diagnostics cpu1
until 100ms
time detail
diagnostics boot
diagnostics cpu0
diagnostics cpu1
```

If `boot.attempts` grows while `boot.failures` stays zero, the loader
keeps finding a bootable image. Check the reset causes and whether a CPU
is held or stalled. A successful load alone says nothing about how far
the application got. When comparing samples, check `frontier` in
`time detail`. Short runs can advance the virtual clock before the next
scheduling round executes. In a GDB session, use `monitor time detail`
and `monitor diagnostics boot` to inspect a stopped machine.

The ESP32 and ESP32-S3 expose software and RTC watchdog reset requests
as `rtc.sw_pro_resets`, `rtc.wdt_pro_resets` and corresponding `app` and
`system` fields. Multiple requests can precede one boot. On the classic
ESP32, `dport.app_releases` counts transitions out of DPORT hold.
Read `dport.last_release_addr` after the count increases to see the
address at that transition. RTC hold can still prevent execution.
These observations belong to the machine instance and survive both
reset and loading a snapshot.

To stop on the first sample showing a second boot, use the console's
`wait` command. This example polls every 100 microseconds for up to
100 milliseconds of virtual time.

```text
wait boot attempts >= 2 100ms 100us
diagnostics boot failures
diagnostics cpu1 held
wait cpu0 pc changed 1ms 10us
time raw
```

`wait` also checks the initial state and the timeout. It can miss a
short-lived value between samples. Use `help wait` for all comparisons.

## Saving and resuming a run

```sh
rsemu run apple1 --headless --for 1ms --save-state first.state
rsemu run apple1 --headless --load-state first.state --until 2ms --save-state resumed.state
rsemu run apple1 --headless --for 2ms --save-state whole.state
rsemu snapshot diff whole.state resumed.state
```

Use the same board, parameters and media on both runs. `--for` adds a
duration to the restored clock. `--until` sets an absolute virtual time.
An earlier deadline leaves the machine where it is. Each duration rounds
down to the internal clock resolution, so use absolute times when matching
an uninterrupted run exactly. The monitor accepts `until 2ms` too.

`--load-state` and `--save-state` can name the same file. Saving needs
space for a temporary file in the same directory. A deterministic
headless run uses the same capture for the file and the final state hash.
Use `--no-state-hash` to skip hashing, for example when timing a run.

Resuming leaves automatic battery saves alone. Pass `--nvram <file>` to
select one explicitly. A snapshot that refers to a disk image expects the
original file at the same path. Rewinding the machine cannot undo writes
to that image.

To continue an input replay, supply the same `--replay-input` log on
both runs. The checkpoint includes unread bytes on named character
ports, even part of a line of typed input. Older checkpoints lack those
bytes. Capture output to a different file for each interval.

## Inspecting save states

```sh
rsemu snapshot info first.state
rsemu snapshot hash first.state
rsemu snapshot diff first.state resumed.state --pages
rsemu snapshot extract first.state /clock > clock.bin
rsemu snapshot extract first.state wram --offset 0x100 --length 64 > sample.bin
rsemu snapshot info browser.rsemustate
rsemu snapshot raw browser.rsemustate > native.state
```

These commands read native snapshots and version 1 browser downloads
without booting the machine.
`info` lists the memory map and each chunk's path, class, state version and
payload size. `extract` writes one raw payload to stdout, including any
device-specific length prefixes. `hash` reports the FNV-1a value used by
the deterministic run summary. Both hashes exclude the `/chardev`
host input queues. A replay may already have queued several events
for the same guest instant when a live recording has seen only one.
`diff` reports changes to the machine layout and to individual chunks,
including the first differing byte offset within a changed payload.
It exits with 0 for identical files, 1 for differences and 2 for an invalid
command or input. This compares the stored bytes. Only loading a snapshot
checks device-specific payloads and applies migrations.

Use `diff --pages` to see which parts of a changed chunk to extract.
Adjacent changed 4 KiB blocks appear as one byte range, with an exclusive
end clipped to the longer payload. These are offsets from the start of
the stored chunk, including any length prefixes. They are independent of
guest addresses and of the live RAM dirty log. `extract` defaults to
offset zero and all remaining bytes. Both options accept decimal,
hexadecimal and binary units such as `4K`. A request extending beyond
the payload fails before any bytes are written.

For browser downloads, `info` also reports the media key. `diff` flags a
changed or missing key even if the native payloads match. `hash` only sees
the native payload. Use `raw` to write that payload unchanged to stdout.
Redirect it to a **new file**. The exported copy loses the browser's media
identity check. Verify the machine, cartridge and staged media before
using it with `--load-state`.

## Inspecting input recordings

```sh
printf 'key 0x61 down\nrun 1ms\nsave-input first.rpl\nkey 0x61 up\nrun 1ms\nquit\n' |
  rsemu monitor apple1 --record-input full.rpl
rsemu input info full.rpl
rsemu input list full.rpl --channel input:mon --limit 10 --decode
rsemu input extract full.rpl 0 > first-event.bin
rsemu input slice full.rpl --until 1ms > before.rpl
rsemu input diff first.rpl before.rpl
rsemu input slice full.rpl --from 1ms > after.rpl
rsemu input merge before.rpl after.rpl > joined.rpl
rsemu input diff full.rpl joined.rpl
```

These commands validate the entire log, including events beyond a filter.
`info` reports per-channel counts and payload sizes. `list` shows the original
zero-based event indices. Add `--decode` to display key and pointer values
on input channels. `extract` writes one raw payload. A recording can
contain typed text and network traffic. Keep it and any extracted bytes private.

`slice` writes a replay file to stdout with the original machine shape, event
order and timestamps. Redirect it to a **different file**. Both `list` and
`slice` accept `--channel kind:name`, an inclusive `--from`, an exclusive
`--until`, `--skip` and `--limit`. Skip and limit count matching events in
that order, so you can select one of several events at the same time.
For example, `rsemu input slice full.rpl --skip 1 --limit 1 > second.rpl`
selects the second event. A slice copies contiguous ranges directly from the
validated recording. Removing input can change guest execution. Repeat the
same initial conditions and use the same frontend to replay its channels,
for example `rsemu monitor apple1 --replay-input full.rpl`.

`merge` combines two recordings of the same machine shape. It checks both
files before writing to stdout. Guest times stay absolute. At the same
instant, events from the first file precede events from the second, with
the order within each file preserved. Merging overlapping intervals keeps
duplicates. Redirect the result to a new file.

Times accept durations down to picoseconds or an exact `@count` from
`input list` or the monitor's `time raw`. A count is in 2⁻⁶⁴ seconds.
These values also work with `run --until` and the monitor's `until`.
The nanoseconds shown alongside each event are rounded for display.

`diff` compares the machine shapes and reports the first differing event,
including a differing payload offset. It exits with 0 for matching logs,
1 for a difference and 2 for an invalid command or input. Regular file
saves with `--record-input` or `save-input` replace the old recording through
a temporary file in the destination directory.

## Editing a machine as JSON

```sh
rsemu convert apple1 --json > board.json
rsemu convert board.json --machine > board.machine
rsemu convert board.machine | rsemu convert - > copy.machine
cmp board.machine copy.machine
```

`convert` accepts a shipped board name, a file or `-` for stdin. Without a
destination flag, a leading `{` selects JSON input. The output preserves
source order, comments, indentation, escapes and line endings. Conversion
works on one UTF-8 source file. It leaves includes unopened and expressions
unevaluated, so you can edit templates without board media.

The root object has one key, `rsemu.machine.v1`. Its array mixes literal
source text with single-key objects for statements and fields. Inside
a `property`, for example, change `{"value": "16"}` to `{"value": "32"}`
to edit a numeric value. Field strings contain machine syntax, including
any quotes around a string literal. Converting back runs the machine
parser and checks the field names and boundaries. Device class and property
checks happen separately when resolving and validating a machine.

Rust tools can call `rsemu::machine::projection::{to_json, from_json}`
with a diagnostic filename and the input text. Both work with `no_std`
and `alloc`.

## Checking a machine without booting it

```sh
rsemu validate apple1 -p ram=8K --map
rsemu validate esp32 --map-at mem:0x4006ff40
rsemu validate esp32 --devices --wires
rsemu convert board.json --machine | rsemu validate - --all
```

`validate` resolves the machine using the same parameters and built-in
includes as `run`. It checks the expanded description against the available
classes and their schemas, then lists the media slots. The run command
can supply defaults for some slots. Validation opens no media, creates no
devices and executes no guest code. A device constructor can still reject
a setting or an image at startup.

Use `--clocks` for oscillator frequencies and clock ratios, `--devices` for object
names and classes, `--map` for address spaces and mappings, and `--wires`
for pin connections and supply rails. `--all` combines these listings.
Mapping addresses and sizes are hexadecimal. The command returns 0 on
success, 1 for a failed check and 2 for invalid arguments or unreadable input.

To look up a guest address, use `--map-at [space:]address`. Decimal and
`0x` hexadecimal addresses work. Without a space name the lookup reports
every matching window in every space. The ESP32 example above finds
`boot.trampoline` at offset `0x40` into its window. Offsets are relative
to the window base, before aliases and mirroring. This lookup shows static
declarations, so overlapping mappings can all appear. An unknown space
or an unmapped address returns 2. Combine with `--dot` to graph the result.

On a large board, use `--wires-for` with a device name or one connected
port. For example, `rsemu validate esp32 --wires-for cpu1.reset` lists the
DPORT, RTC and timer group 1 reset drivers. `--wires-for cpu1` also shows the hold and
interrupt lines. This filter applies to both text and graph output.
The summary counts still cover the whole board.

To draw the connections, send `--dot` output to Graphviz. For example,
to inspect the ESP32 reset and interrupt wires, run

```sh
rsemu validate esp32 --wires --dot | dot -Tsvg > esp32-wires.svg
```

With no listing flags, `--dot` includes every device, clock, memory mapping
and wire. Combine `--clocks`, `--map` and `--wires` to draw just those
connections and their endpoints. Add `--devices` to keep unconnected
devices. Edges show clock ratios, address ranges, read and write paths
for split mappings, or port names. The graph shows the declared topology
before devices run. Graphviz is needed only to render it.

## What it runs

Each board's `.machine` file lives in the `machines/` directory of the
[family crate](docs/README.md) that registers it. The CLI includes the
descriptions for the boards selected at build time.

| Family | Machines | Where it stands |
| --- | --- | --- |
| Nintendo | `nes-ntsc`, `nes-pal`, `gameboy`, `snes-ntsc`, `snes-pal` | NES passes AccuracyCoin 141/141; Game Boy passes blargg's CPU suite |
| Sega | `sms-ntsc`, `sms-pal` | Master System: Z80, VDP, PSG, Sega mapper |
| 8-bit computers | `apple1`, `beneater-6502` | interactive over a terminal |
| Commodore Amiga | `amiga-a500` … `amiga-a4000t`, `amiga-cd32` | boot Kickstart and Workbench from your own ROMs |
| Apple Macintosh | `mac-plus`, `mac-classic` | boot Apple's ROM and System software |
| PC | `pc-at`, `pc64`, `q35`, `q35-linux`, `q35-uefi` | FreeDOS on `pc-at`; Linux on `q35-linux`, also SMP |
| RISC-V and AArch64 | `riscv-virt`, `arm64-virt` (and `-smp`) | boot Linux, single and dual processor |
| ARM embedded | `stm32f205`, `stm32f407`, `stm32f427`, `stm32f469`, `stm32l475`, `stm32l476`, `stm32l476-firewall`, `stm32l496`, `stm32l4s5`, `stm32c011`, `stm32f042`, `st31h320`, `stm32h573`, `stm32h573-tz`, `stm32h743`, `stm32h753`, `stm32h747`, `stm32h757`, `stm32u575`, `stm32u585`, `stm32u585-tz`, `stm32wb55`, `stm32wb35`, `nrf52832`, `nrf52840`, `mk82fn256`, `sam4s4a`, `samd51j20a`, `bitbox02`, `rp2350a`, `arm926` | run vendor HAL firmware; the WB boards include a model of the BLE coprocessor; `bitbox02` runs a released BitBox02 firmware to its UI and takes taps on its sliders; `rp2350a` boots Raspberry Pi's own mask ROM into pico-sdk firmware; `st31h320` is a secure MCU that runs user code with no vendor image, and answers on an ISO 7816 line |
| Raspberry Pi | `raspi0` | a Pi Zero (BCM2835, ARM1176JZF-S): the SeedSigner OS card boots Linux to its init process |
| Raspberry Pi Zero 2 W | `raspi02w` | four Cortex-A53 cores with AArch64 EL1 entry and ARM-local interrupts |
| SeedSigner | `seedsigner` | `raspi0` with the Waveshare 1.3" HAT: its ST7789 as the display, its joystick and keys on the host keyboard |
| Espressif | `esp32`, `esp32s3` | the Blockstream Jade and Jade Plus parts (two Xtensa cores each): an ESP-IDF app image boots straight off the flash, with no Espressif ROM shipped |

Plus a set of small synthetic boards that give one subsystem somewhere to run
(`nvme-mini`, `xhci-mini`, `usb-mini`, …).

CPU cores: MOS 6502/65C02, WDC 65C816, Zilog Z80, Sharp SM83, Sony SPC700,
Intel x86 (8086 to x86-64), Motorola 680x0 with the 68881/68882, MIPS R3000A,
SuperH SH-4A, RISC-V RV64GC, and ARM (ARMv5TE, ARMv6KZ and ARMv7-A, ARMv6-M/v7-M/v8-M,
AArch64). Each ships with a conformance suite and a known-failures ledger;
the measured results are in [`docs/status.md`](docs/status.md).

## Design, in brief

- **Pure Rust.** The frontend links the framework and the family crates
  selected by Cargo features.
- **Deterministic by default.** Runs are bit-reproducible across hosts and
  execution engines, which is what makes save states, record/replay and the
  regression suite possible.
- **Time follows the crystals.** Clock domains are exact integer ratios of
  their oscillator; no floats in the time path.
- **Accuracy is measured**, against published conformance suites.
- **Generic first.** No device type appears in a `core::` signature.
- **`no_std` + `alloc` core**, multithreaded by design, and it runs in the
  browser: `wasm32-unknown-unknown` is a CI target.
- **`unsafe` is quarantined** to seven named subsystems.
- **One crate per family, one feature per component.** For example,
  `machine-nes` enables the NES devices and the 6502 CPU.

The reasoning behind each is in [`rsemu-core`: `rsemu-core/docs/design.md`](https://github.com/rsemu/rsemu-core/blob/master/docs/design.md).

## Embedding in Rust

Use [`rsemu-core`](https://docs.rs/rsemu-core) with the family crates for
your hardware. The [crate index](docs/README.md) lists the owners of the
CPU cores, devices and boards. For example, an Apple 1 embedder can use
the following dependencies.

```toml
[dependencies]
rsemu-core = "0.2"
rsemu-dev-apple = { version = "0.2", features = ["machine-apple1"] }
```

```rust
fn main() -> rsemu_core::Result<()> {
    let mut catalog = rsemu_core::machine::Catalog::new();
    rsemu_dev_apple::register(&mut catalog)?;
    assert!(catalog.machine("apple1").is_some());
    Ok(())
}
```

For the complete set of families selected by the frontend, call
`rsemu::compose()?`. The CLI, browser and C ABI use that same catalog.
`rsemu::VERSION` and `rsemu::build_info()` describe the frontend build.

### Migrating Rust imports

Version 0.0.33 was the last monolith. Version 0.0.36 was the last release
with the legacy family imports. Add each [owning crate](docs/README.md) to
your dependencies and enable the features your code uses on that crate.

| Old path | Direct import |
| --- | --- |
| `rsemu::Error`, `rsemu::Result` | `rsemu_core::Error`, `rsemu_core::Result` |
| `rsemu::core::space`, `rsemu::machine::Machine` | `rsemu_core::space`, `rsemu_core::machine::Machine` |
| `rsemu::bus::spi` | `rsemu_bus::spi` |
| `rsemu::cpu::arm`, `rsemu::dev::stm32` | `rsemu_cpu_arm`, `rsemu_dev_stm32` |
| `rsemu::machine::catalog::NES_NTSC` | `rsemu_dev_nes::machines::NES_NTSC` |
| `rsemu::host::input`, `rsemu::host::gdb` | `rsemu_core::host::input`, `rsemu_host::gdb` |
| `rsemu::float`, `rsemu::ir`, `rsemu::jit` | `rsemu_float`, `rsemu_ir`, `rsemu_jit` |
| `rsemu::accel`, `rsemu::fw`, `rsemu::usermode` | `rsemu_accel`, `rsemu_fw_pcbios`, `rsemu_usermode` |

The frontend still provides `rsemu::machine::catalog` and
`rsemu::machine::default_migrations()`. For a runtime lookup, use
`catalog.machine("nes-ntsc")` on the catalog returned by `rsemu::compose()?`.

Use the hooks on that same catalog to find the adapters for the enabled
families. Pass `catalog.hooks().gdb_arches()` to `rsemu_core::debug::for_cpu`,
`catalog.hooks().traces()` to `rsemu_host::trace::install_hooks` and
`catalog.hooks().pads()` to `rsemu_core::host::input::take_pad`. The returned
pad port works with `rsemu_core::host::input::PadPortSink`.

## Build

```sh
cargo build              # library + the rsemu binary
cargo test --all-features
cargo run -- --version

cargo build --no-default-features   # no_std core, as CI checks it

scripts/check.sh         # everything CI gates on, per commit
```

MSRV is 1.95. WebAssembly, the C ABI, fuzzing and the dependency list are in
[`docs/building.md`](docs/building.md); the browser demo is in
[`web/README.md`](web/README.md).

## Documentation

| | |
| --- | --- |
| [`docs/status.md`](docs/status.md) | conformance results per CPU core, and the machine list |
| [`docs/boards.md`](docs/boards.md) | the boards that boot third-party software, and where each one stops |
| [`rsemu-core`: `rsemu-core/docs/execution.md`](https://github.com/rsemu/rsemu-core/blob/master/docs/execution.md) | interpreter, translation IR and JIT backends, hardware acceleration |
| [`rsemu-core`: `rsemu-core/docs/design.md`](https://github.com/rsemu/rsemu-core/blob/master/docs/design.md) | the design principles, in full |
| [`docs/building.md`](docs/building.md) | gates, fuzzing, WebAssembly, the C ABI, dependencies |
| [`docs/README.md`](docs/README.md) | the index of primary sources, and of where each CPU, device and board page lives: in the crate that implements it |
| [`ROADMAP.md`](ROADMAP.md) | the architecture, the machine description language, the phase plan |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | read before your first patch |

**For LLMs and agents:** [`llms.txt`](llms.txt) is the index, and
[`llms-full.txt`](llms-full.txt) is one self-contained guide with compiled
examples: picking a crate, embedding a board, snapshots, record/replay,
user-mode execution and writing a device.

## License and provenance

MIT — see [LICENSE](LICENSE).

rsemu is written **clean-room from hardware documentation**. MIT cannot absorb
GPL'd code, so copyleft sources are off limits to contributors — **the QEMU
source tree above all**, along with Bochs, DOSBox, MAME, VICE, Dolphin, PCSX2
and every other GPL/LGPL emulator. We work from datasheets, ISA manuals, the
NESdev wiki, Pan Docs and real hardware; permissively licensed code is welcome
with its attribution intact. Benchmarking against a GPL emulator is fine —
that is black-box use, not derivation. **TianoCore EDK II is readable**: it is
BSD-2-Clause-Patent, so it is a reference rather than a hazard, and it is the
one substantial open firmware implementation that is not copyleft. SeaBIOS,
coreboot and QEMU's firmware are not.

**No guest image is shipped and none will be.** Kernels, BIOS images, cartridges
and conformance corpora are fetched by rsemu/.github's `scripts/fetch-testdata.sh` into an
ignored directory and gated behind an environment variable — running a GPL
binary as an emulated guest is ordinary use, while redistributing one from this
repository would not be. The one firmware here is `rsemu-fw-pcbios/src/pcbios`, which is
ours.

See [CONTRIBUTING.md](CONTRIBUTING.md) before your first patch, and
[`ROADMAP.md` §1](ROADMAP.md) for the full policy.
