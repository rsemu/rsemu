//! A reader's USART and an ST31H320 on opposite sides of an ST8034 (#307).
//! The card waits for reset release and sends one byte. The reader replies.
//! No application or card protocol is required to exercise the link.

#![cfg(all(
    feature = "machine-st31h320",
    feature = "dev-st8034",
    feature = "dev-stm32"
))]

use rsemu::machine::catalog;
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::{Machine, build};
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

const BOARD: &str = r#"
include "st31h320-chip.machine"
machine "reader" {
  osc pclk = 30000000 Hz
  space host { width = 32 }
  object pins "st.gpio" { }
  object port "st.usart" {
    clock = pclk, variant = "f4", link = "reader", side = "a"
  }
  object slot "st.st8034" {
    clock = pclk, clock-hz = 30000000, clkin-hz = 7500000
    link = "reader", card = "iso7816"
  }
  instance se = st31h320()
  map host 0x40020000 size 0x28 = pins
  map host 0x40004400 size 0x1c = port
  wire pins.p0 -> slot.cmdvccn { pull = "up" }
  wire pins.p1 -> slot.rstin { pull = "down" }
  wire slot.rst -> se.sec.rst-pin
}
"#;

fn board() -> Machine {
    let mut options = catalog::build_options().unwrap();
    let mut flash = vec![0xff; 0x100];
    // Thumb: LDR r0, literal / MOVS r1, value / STR r1, [r0] / B past literal.
    for (address, value) in [
        (0x4000_2b08u32, 2), // stop watchdog
        (0x4000_5594, 0),    // unpark IART
        (0x4000_2194, 4),    // enable IO0 output
        (0x4000_2508, 1),    // RUN, single-byte mode
        (0x4000_2518, 0x3b), // direct convention
    ] {
        flash.extend([1, 0x48, value, 0x21, 1, 0x60, 1, 0xe0]);
        flash.extend(address.to_le_bytes());
    }
    flash.extend([0xfe, 0xe7]); // b .
    options.realize.media.insert("st31-flash", flash);
    build(
        "reader.machine",
        BOARD,
        &catalog::registry().unwrap(),
        &options,
    )
    .unwrap()
}

fn write(m: &Machine, addr: u64, value: u64) {
    m.space("host")
        .unwrap()
        .write(addr, Width::U32, value, MemAttrs::DEFAULT)
        .unwrap();
}

fn read(m: &Machine, space: &str, addr: u64) -> u64 {
    m.space(space)
        .unwrap()
        .read(addr, Width::U32, MemAttrs::DEFAULT)
        .unwrap()
}

#[test]
fn card_boot_and_a_character_in_each_direction_after_reset_release() {
    const ODR: u64 = 0x4002_0014;
    const SR: u64 = 0x4000_4400;
    const DR: u64 = SR + 4;
    let mut m = board();
    write(&m, SR + 0x14, 1 << 5); // CR3.SCEN
    write(&m, SR + 0x0c, (1 << 13) | 12); // UE, TE, RE
    write(&m, ODR, 1);
    write(&m, 0x4002_0000, 5); // two push-pull outputs
    write(&m, ODR, 0); // activate with reset held low
    m.run_for(GlobalTime::from_nanos(4_000_000)).unwrap();
    assert_eq!(read(&m, "host", SR) & 0x20, 0);
    assert_eq!(
        read(&m, "se.mem", 0x4000_2194),
        0,
        "card still held in reset"
    );
    let snapshot = m.save().unwrap();
    for restored in [false, true] {
        if restored {
            m = board();
            m.load(&snapshot).unwrap();
        }
        write(&m, ODR, 2); // RSTIN high
        m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
        assert_ne!(read(&m, "host", SR) & 0x20, 0);
        assert_eq!(read(&m, "host", DR), 0x3b);
        write(&m, DR, 0x52);
        m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
        assert_ne!(read(&m, "se.mem", 0x4000_2510) & 1, 0);
        assert_eq!(read(&m, "se.mem", 0x4000_251c), 0x52);
    }
}
