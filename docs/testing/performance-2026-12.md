# Emulator performance in December 2026

Runs used a shared Linux x86-64 host with an AMD Ryzen Threadripper 9970X.
The December 31 measurements used Rust 1.101.0 and the earlier runs used
Rust 1.100.0. Timings vary with load. The [reference benchmarks](../bench-host.md)
use their own workloads. These measurements leave the QEMU comparison open.

## ARM, x86 and input recording, December 31

### ARM user space

[Issue #333](https://github.com/rsemu/rsemu/issues/333) concerns ARM Linux
programs built for Thumb-2. The A-profile translator can now keep a preload
or a nonblocking hint inside a block. It also uses independent 1 KiB entries
for native data accesses. This matters when adjacent pages have different
mappings or permissions. A core on permanently shared memory still uses
the slower path that observes the shared exclusive monitor.

The first two rows isolate the memory change from ARM 0.4.28 and JIT 0.2.7
to ARM 0.4.29 and JIT 0.2.8. The last row isolates hint handling using the
same new benchmark on both builds, before and after
[the hint change](https://github.com/rsemu/rsemu-cpu-arm/commit/c163e02).
Each cell is the median of 12 process runs in alternating order, in millions
of guest instructions per second. Guest fingerprints and cycle counts matched.

| arm32_dispatch kernel | Earlier | Updated |
|---|---:|---:|
| mmu-v5 | 174.24 | 245.10 |
| mmu-v7 | 170.38 | 220.41 |
| t2-hints | 26.39 | 382.26 |

The last kernel puts a preload and an alignment NOP in every iteration.
It measures the cost of repeatedly leaving translated code. Other kernels
did not get that speedup. Across five controls, Callgrind counts in the
CPU budget loop changed by less than 0.002% with hint handling. Timings
varied more. In a longer 20-pair control the median for `t2-mem` fell
from 238.23 to 208.59 million guest instructions per second.

To run these kernels from the updated ARM repository, use

```sh
for name in mmu-v5 mmu-v7; do
    cargo bench --all-features --bench arm32_dispatch -- \
        --engine jit-host --only "$name" --stats --insns 3500000 --reps 9
done
cargo bench --all-features --bench arm32_dispatch -- \
    --engine jit-host --only t2-hints --stats --insns 3200000 --reps 3
```

For a guest-level check, two release builds of nixvm 0.1.2 ran the same
Alpine armv7 BusyBox programs offline with `NIXVM_CPUS=1` and `--jit`.
The earlier build used ARM 0.4.28, JIT 0.2.7 and core 0.2.17. The updated
build used [ARM ca54393](https://github.com/rsemu/rsemu-cpu-arm/commit/ca54393),
JIT 0.2.8 and core 0.2.19. These are median CPU seconds over 14 alternating
pairs. Each program read the same 9,280,000 bytes, compressed for the
gzip test. Each result was checked against the input on the host.

| BusyBox program | Earlier | Updated |
|---|---:|---:|
| sha256sum | 2.240 | 1.412 |
| gzip -dc | 1.661 | 1.374 |
| wc -l | 2.699 | 1.814 |

A separate Debian armhf check used `apt-get -s --no-install-recommends
install build-essential autoconf` against a local reduced package index.
All 12 pairs produced the same 49-package plan. Median CPU time changed
from 23.17 to 22.36 seconds. This simulation excludes downloads, unpacking
and installation. The Alpine results cannot predict end-to-end install time.

### x86 interpreter

For [issue #336](https://github.com/rsemu/rsemu/issues/336), the following
table compares x86 0.4.13 with
[x86 49108f4](https://github.com/rsemu/rsemu-cpu-x86/commit/49108f4).
These are inclusive Callgrind host instructions in `X86::run_budget` per
guest instruction. Smaller counts mean less host work in this loop.
Neither wall time nor another emulator is measured here.

| World and kernel | Earlier | Updated |
|---|---:|---:|
| long64/load-heavy | 755.07 | 714.08 |
| long64/call-ret | 780.86 | 745.87 |
| long64/alu-loop | 587.89 | 534.33 |
| paged32/memcpy | 650.04 | 600.61 |
| prot32/branchy | 551.17 | 498.85 |

Build with `cargo bench --all-features --bench x86_dispatch --no-run`
in the x86 repository. Set `bench` to the printed executable path and run
one row per process. The warm-up and the single timed run each execute
one million guest instructions, so divide the inclusive count by two million.

```sh
valgrind --tool=callgrind --callgrind-out-file=load.cg \
    "$bench" --interp --path budget --only long64/load-heavy --insns 1000000 --reps 1
callgrind_annotate --inclusive=yes load.cg
```

### Input recordings

Core 0.2.18 introduced borrowed input events. `rsemu input slice` can
validate the recording and copy ranges of the original bytes without
building a second owned log. For a 700,000-event file of 42,700,291 bytes,
12 paired runs gave the following process medians. The output files
matched byte for byte, including events with identical timestamps.

| Events retained | Earlier CPU ms | Updated CPU ms | Earlier peak KiB | Updated peak KiB |
|---|---:|---:|---:|---:|
| All | 195.17 | 54.44 | 221,296 | 48,210 |
| Every other event | 92.64 | 48.27 | 134,776 | 53,890 |
| None | 34.03 | 34.99 | 47,824 | 48,272 |

The input file stays in memory. Alternating channels require an additional
range per retained event. Even an empty selection checks the whole file.

## Wired SPI and Cortex-M interrupt checks, December 21

[Issue #295](https://github.com/rsemu/rsemu/issues/295) identified two
costs during a display update. These tests isolate them with synthetic
guests. The original Passport firmware and its `SCR` setting are unverified.

### One row over SPI1

The [H753 test](../../tests/stm32h753_panel.rs) wires an ST7789 to SPI1,
with chip select on PA15 and D/C on PE15. It sets RGB565, reads the
format back over MISO, then sends 240 alternating red and blue pixels
from AXI SRAM through DMA2. At a 32 MHz serial clock, both modes completed
the 480-byte transfer in **120 µs** of guest time with the same pixels.

| Delivery | Scheduler rounds for the row | Host instructions for the full test |
| --- | ---: | ---: |
| Forced per edge | 7,680 | 320,579,435 |
| Automatic | 480 | 71,047,254 |

The two measurements run separately. The round count polls EOT after
each quantum. Callgrind runs the row uninterrupted with `Machine::run_for`
and counts the whole executable, including setup and checks. The 78%
reduction in host instructions applies to this test on frontend 0.0.42
with [display c016b30](https://github.com/rsemu/rsemu-dev-display/commit/c016b30),
[STM32 dadab87](https://github.com/rsemu/rsemu-dev-stm32/commit/dadab87)
and [Arm 74ec565](https://github.com/rsemu/rsemu-cpu-arm/commit/74ec565).
With STM32 at `a576574` instead, Memcheck counted 72,299 allocations
for automatic delivery. Removing temporary pin and DMA lists reduced
that to 71,342, including board construction.

The four-line panel lets the master drive all due edges together. A GPIO
change on CS, D/C or reset first delivers any earlier edges. A timed
tearing-effect output, an observer on the clock net or another runnable
sharing the crystal can still require individual edges.

From the frontend checkout, use the executable path Cargo prints for
`stm32h753_panel` as `test_bin`.

```sh
features=std,ram-wide,machine-stm32h753,dev-st77xx
RUSTFLAGS='-D warnings' cargo test --release --no-default-features --features "$features" --test stm32h753_panel -- --nocapture
for mode in per_edge automatic; do
    valgrind --tool=callgrind "$test_bin" --exact "uninterrupted_$mode" --test-threads=1
done
```

### Mixed H753 workload

The existing `stm32h753_round_cost` workload exercises SPI4 flash reads,
DMA, TIM2 interrupts and I²C together. With Arm 0.4.10, the switch from
STM32 `a576574` to `dadab87` reduced whole-process host instructions
from 1,433,921,783 to 1,415,970,720 (1.25%). Each run booted for 2 ms of
guest time. During the next 4 ms both runs completed 200 passes, handled
40 timer interrupts and received 160 I²C bytes. Wall times varied under
load. From each STM32 checkout, use a separate target directory and set
`test_bin` to the executable Cargo prints.

```sh
features=machine-stm32h753,dev-flash-spinor,dev-at24c
RUSTFLAGS='-D warnings' cargo test --release --features "$features" --test stm32h753_round_cost --no-run
RSEMU_ROUND_MS=4 valgrind --tool=callgrind "$test_bin" --ignored --nocapture --exact host_time
```

### Interrupt checks with SCR.SEVONPEND

The Cortex-M interpreter used to repeat arbitration before every instruction
with `SEVONPEND` set. It now keeps the result and pending bits until an
input changes, an instruction can affect exception state, or either
SysTick pends. New input events are counted before the instruction so
that a `WFE` can consume one exactly once.

The `systick` and `sevpend` guests run the same Cortex-M4 loop with a
SysTick interrupt every 1,000 cycles. Only `sevpend` sets the bit.
Both builds used the benchmark from `74ec565`, first with the library
from `155e357` and then with `74ec565`. Each rate is the median of ten
paired runs on logical CPU 8 after one warm-up pair, alternating which
build ran first. We dropped pairs when the sibling hardware thread was
more than 20% busy during either run. All nine guests matched their
register and cycle digests between builds. Both timer guests ended at
`f5bd9ee63b7362a1`.

| Guest | Before, Mcycles/s | After, Mcycles/s | Before, host instructions | After, host instructions |
| --- | ---: | ---: | ---: | ---: |
| `systick` | 116.59 | 120.30 | 411,248,103 | 407,192,572 |
| `sevpend` | 65.53 | 119.93 | 656,833,304 | 408,044,097 |

In `rsemu-cpu-arm`, set `bench` to the executable Cargo builds. The rates
use five million instructions per run. Callgrind 3.27.1 counts a separate
one-million-instruction run including the harness's 100,000 calibration
steps. Calls to `Exec::step_prologue` in the `sevpend` run fell from
1,071,071 to 104,033. Single stepping still requires fresh arbitration.

```sh
RUSTFLAGS='-D warnings' cargo build --release --bench v7m_dispatch --features cpu-arm-v7m-fp,cpu-arm-v8m,rsemu-core/ram-wide
taskset -c 8 "$bench" --no-step --insns 5000000 --reps 1
for guest in systick sevpend; do
    valgrind --tool=callgrind "$bench" --no-step --guest "$guest" --insns 1000000 --reps 1
done
```

## Combined machine measurements

The following measurements are from December 14.

All 13 STM32 workloads ran faster in the paired timing runs. The WB55
exceeded real time in each workload. With DMA it reached 69.85 million
cycles/s, just below the benchmark's separate 70 million target for a
64 MHz part. At 168 MHz the F407 reached 0.81× in
the busy loop and 0.41× when polling with DMA. The [earlier machine
measurements](#full-machines) below predate this round.

The baseline was frontend 0.0.38 with core 0.2.5, bus 0.2.3, Arm 0.4.3,
RISC-V 0.2.4, STM32 0.3.1, SM83 0.2.3 and Game Boy 0.2.4. The second
build used frontend `bc9930a7`, core 0.2.6, bus 0.2.4, Arm `e2add3a`,
RISC-V `af95375`, STM32 `8745406`, SM83 0.2.4 and Game Boy 0.2.5.
These runs use the interpreter. They include the shared RAM changes,
the Cortex-M exception fast path, RISC-V instruction fetch changes,
APB synchronization and STM32 timer updates.

Each timing pair ran the two builds on the same logical CPU, alternating
which ran first. We discarded pairs if the other hardware thread on that
core was busy more than 20% of the time during either run. Each cell is the
median of five accepted runs of `board_realtime --runs 3 --millis 30` with
the corresponding board and workload filter. The values are **millions of
guest cycles per wall-clock second**.

| Workload | F407 before | F407 after | WB55 before | WB55 after |
| --- | ---: | ---: | ---: | ---: |
| Busy | 115.41 | 135.24 | 114.35 | 133.47 |
| SysTick | 107.48 | 126.60 | 104.36 | 129.07 |
| Timer | 102.92 | 127.10 | 100.80 | 120.47 |
| Poll | 89.75 | 118.88 | 75.42 | 84.76 |
| Wait | 82.37 | 110.52 | 61.63 | 71.35 |
| Wait with DMA | 58.49 | 69.34 | 61.94 | 69.85 |
| Busy at 4 MHz | — | — | 111.34 | 123.14 |

Callgrind 3.27.1 counted **host instructions** for the full executable,
including setup and warm-up. Build both benchmarks with the same features
and run the resulting executables under Callgrind.

```sh
features=std,ram-wide,machine-nes,machine-apple1,machine-gameboy,machine-sms,machine-riscv-virt,machine-stm32wb55,machine-stm32f407
RUSTFLAGS='-D warnings' cargo build --release --no-default-features --features "$features" --bench frame_time --bench board_realtime
```

For `board_realtime`, use `--only FILTER --runs 1 --millis 4`. The benchmark
warms up each workload for 20 ms of virtual time. The `wait` filter runs
both wait workloads. A separate run with `--census --runs 3 --millis 30`
matched the original scheduler rounds, budgets, events and device counts
on all 13 workloads.

| Filter | Before | After | Change |
| --- | ---: | ---: | ---: |
| stm32f407/busy | 1,011,855,109 | 805,037,618 | −20.44% |
| stm32f407/systick | 1,103,639,975 | 838,829,948 | −23.99% |
| stm32f407/tim | 1,115,866,083 | 851,451,696 | −23.70% |
| stm32f407/poll | 577,783,245 | 425,032,851 | −26.44% |
| stm32f407/wait | 1,346,877,958 | 1,006,514,703 | −25.27% |
| stm32wb55 | 2,844,764,439 | 2,308,677,829 | −18.84% |

For `frame_time`, use `--only NAME --frames N`. All five warm-up hashes
matched their respective golden files. The Game Boy now starts from the
measured DMG handover state, so its reference hashes changed. RISC-V
executes 60 warm-up intervals before the single timed interval.

| Name | N | Before | After | Change |
| --- | ---: | ---: | ---: | ---: |
| apple1 | 50 | 925,637,806 | 927,778,295 | +0.23% |
| gameboy | 64 | 2,295,620,500 | 2,235,101,308 | −2.64% |
| nes-ntsc | 24 | 9,126,484,066 | 8,423,725,145 | −7.70% |
| sms-ntsc | 50 | 1,321,254,609 | 1,324,352,278 | +0.23% |
| riscv-virt | 1 | 204,487,392,469 | 171,848,487,596 | −15.96% |

## Timer queue

The [scheduler change](https://github.com/rsemu/rsemu-core/commit/8a3dd2b)
indexes occupied buckets at each level of the wheel. Each run of
`cargo bench --bench timer_queue` in `rsemu-core` checks the next deadline
and token delivery. Scheduling the timers is outside the timed section.
The baseline is `a86a2a9` with the same benchmark added. Each cell is the
median of three interleaved runs pinned to CPU 11. Each run reports the
median of seven samples of 131,072 events.

| Workload | Spacing | Deadline reads per event | Before (ns/event) | After (ns/event) |
| --- | ---: | ---: | ---: | ---: |
| Dense | 1 ns | 1 | 97.0 | 83.8 |
| Serial | 8,680 ns | 1 | 358.3 | 61.1 |
| Scanline | 63,500 ns | 1 | 60.4 | 47.6 |
| Polled timer | 1 ms | 8 | 961.1 | 165.5 |

Callgrind counted 22.59 billion host instructions before and 5.83 billion
after for the entire benchmark, including setup. Many boards use lazy
peripheral updates and rarely put events on this queue. The board census
reports how many queued events actually fired.

## RISC-V execution through the IR interpreter

The [dispatch change](https://github.com/rsemu/rsemu-ir/commit/0261339)
handles instruction boundaries and charges directly in the interpreter loop.
The comparison used `rsemu-jit` at `ab30070` with `rsemu-ir` at `ff0db90`
and `0261339` in turn. From the JIT repository run

```sh
taskset -c 47 cargo bench --features jit-x86 --bench jit_dispatch -- --insns 1500000 --reps 3
```

The harness warms up, takes the fastest of three samples and checks the
final register file against the step interpreter. The table gives the median
of three interleaved pairs in **millions of guest instructions per second**.

| Workload | Cached before | Cached after | Superblock before | Superblock after |
| --- | ---: | ---: | ---: | ---: |
| ALU | 43.2 | 65.5 | 54.2 | 88.0 |
| Memory copy | 25.8 | 32.8 | 39.5 | 61.5 |
| Load-heavy | 13.9 | 15.9 | 29.4 | 40.1 |
| Chain | 27.3 | 36.5 | 59.8 | 125.6 |

## Native code generation

The [JIT compiler](https://github.com/rsemu/rsemu-jit/commit/48d2c1a) stops
tracking register slot bindings after the last read. Compare `ab30070`
with the benchmark added against `48d2c1a`, using IR `0261339` for both.

```sh
cargo bench --features jit-x86,jit-arm64 --bench jit_dispatch -- --compile-only --reps 1
```

Run the resulting executable with the same arguments under
`valgrind --tool=callgrind`. Callgrind 3.27.1 counted **9,830,904,755 →
9,337,254,917 host instructions** (5.02% fewer). Inclusive counts for
`compile_for` fell 4.82% for x86 and 5.48% for Arm64. Wall times varied
under load. All 16 emitted blocks matched after normalizing 138 embedded
descriptor addresses. Both encoders ran on x86-64. This comparison measures
compilation only and did not execute Arm64 code.

## Full machines

The frame run used frontend `6be298b2` with local family changes, including
the Game Boy timer and LCD fixes. All five warm-up state hashes matched.
The Apple I and RISC-V workloads measure fixed virtual intervals without
a display. Each row covers 80 timed intervals.

```sh
features=std,ram-wide,machine-nes,machine-apple1,machine-gameboy,machine-sms,machine-riscv-virt,machine-stm32wb55,machine-stm32f407
taskset -c 16 cargo bench --no-default-features --features "$features" --bench frame_time -- --frames 80
```

| Workload | Median (ms) | p99 (ms) |
| --- | ---: | ---: |
| NES NTSC | 9.063 | 9.328 |
| Game Boy | 1.439 | 1.629 |
| Master System NTSC | 0.878 | 1.045 |
| Apple I | 0.657 | 0.742 |
| RISC-V virt | 97.257 | 103.367 |

The [STM32 benchmark firmware](../../benches/board_realtime.rs) at
`c28072c1` switches the F407 from its 16 MHz reset clock to 168 MHz and
checks TIM2 at 84 MHz. Run `cargo bench --bench board_realtime` for the
default five runs of 200 ms of virtual time. All 13 workloads passed their
guest checks. Three representative workloads show the remaining gap.

| Workload | WB55 at 64 MHz (× real time) | F407 at 168 MHz (× real time) |
| --- | ---: | ---: |
| Busy | 1.853 | 0.709 |
| Wait | 1.107 | 0.515 |
| Wait with DMA | 1.113 | 0.388 |

For attribution, build `board_realtime` using the frame run's feature list.
Run the executable under Callgrind with `--only stm32f407/busy --millis 12 --runs 1`.
The busy loop spent 61.27% of host instructions in `ArmV7m::step_exec` and
17.94% in `Exec::load_store` (exclusive counts). With `--only stm32f407/wait`,
which includes both wait cases, these shares fell to 21.53% and 9.29%.
The timer, address-space reads and scheduler account for more of that path.
Measure both workload types when changing instruction execution.
