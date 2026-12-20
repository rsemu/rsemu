//! A synthetic EEPROM on the second chip select on the SAM4S4A SPI controller. Exercise a
//! complete write and subsequent read across family and snapshot boundaries.
#![cfg(all(feature = "machine-sam4s4a", feature = "dev-ataes132a"))]

use rsemu::machine::catalog;
use rsemu_core::machine::{Machine, build};
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

const BOARD: &str = r#"
include "sam4s4a.machine"
machine "sam4s-eeprom" extends "sam4s4a" {
  object data "atmel.ataes132a" { bus = "spi", interface = "spi", cs = 1 }
}
"#;
const SPI: u64 = 0x4000_8000;

fn put(m: &Machine, at: u64, value: u32) {
    m.space("mem")
        .unwrap()
        .write(at, Width::U32, u64::from(value), MemAttrs::DEFAULT)
        .unwrap();
}

fn transfer(m: &Machine, b: u8) -> u8 {
    put(m, SPI + 12, u32::from(b));
    m.space("mem")
        .unwrap()
        .read(SPI + 8, Width::U32, MemAttrs::DEFAULT)
        .unwrap() as u8
}

fn end(m: &Machine) {
    put(m, SPI, 1 << 24);
}

#[test]
fn sam4s_spi_commits_a_page_only_at_last_transfer() {
    let image = vec![0, 0, 1, 0x20, 9, 0, 0x40, 0, 0xfe, 0xe7];
    let opts = catalog::build_options()
        .unwrap()
        .with_media("firmware", image);
    let mut m = build(
        "sam4s-eeprom.machine",
        BOARD,
        &catalog::registry().unwrap(),
        &opts,
    )
    .unwrap();
    put(&m, 0x400e_0410, 1 << 21); // PMC_PCER0
    put(&m, SPI + 4, 0xd0001); // master, NPCS1
    put(&m, SPI + 0x34, 0x10a); // hold CS between bytes
    put(&m, SPI, 1);
    transfer(&m, 6); // write enable
    end(&m);
    for b in [2, 0, 0x44, 0x12] {
        transfer(&m, b);
    }
    let snapshot = m.save().unwrap();
    for tail in [0x34, 0x56] {
        m.load(&snapshot).unwrap();
        transfer(&m, tail);
        end(&m);
        for b in [3, 0, 0x44] {
            transfer(&m, b);
        }
        assert_eq!(transfer(&m, 0), 0x12);
        assert_eq!(transfer(&m, 0), tail);
        end(&m);
    }
}
