# Emulator performance on 2026-12-14

All runs used Rust 1.100.0 on a shared Linux x86-64 host with an AMD Ryzen
Threadripper 9970X. Timings vary with load. The [reference benchmarks](../bench-host.md)
use their own workloads. These measurements leave the QEMU comparison open.

## Combined machine measurements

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
