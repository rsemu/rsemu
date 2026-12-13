# Emulator performance on 2026-12-14

All runs used Rust 1.100.0 on a shared Linux x86-64 host with an AMD Ryzen
Threadripper 9970X. Timings vary with load. The [reference benchmarks](../bench-host.md)
use their own workloads. These measurements leave the QEMU comparison open.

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
