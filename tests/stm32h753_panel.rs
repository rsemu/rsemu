//! GPIO-selected ST7789 on the H753's wired SPI1 (#295). Compare forced
//! edge delivery with automatic delivery on the same nets. The CPU spins
//! while DMA2 sends one row through DMAMUX1 and SPI1 (RM0433 §§15, 17, 50).

#![cfg(all(feature = "machine-stm32h753", feature = "dev-st77xx"))]

use std::sync::Arc;

use rsemu::machine::catalog;
use rsemu_core::Captured;
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::Machine;
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;
use rsemu_dev_display::sitronix::st77xx::{COLMOD, COLMOD_16BIT, RAMWR, RDDCOLMOD, St77xx};
use rsemu_dev_stm32::spi_h7::Stm32SpiH7;

const RCC: u64 = 0x5802_4400;
const GPIOA: u64 = 0x5802_0000;
const GPIOE: u64 = 0x5802_1000;
const BSRR: u64 = 0x18;
const DMA2_S4: u64 = 0x4002_0470;
const TX: u64 = 0x2400_0100;
const BYTES: u64 = 2 * 240;

const SPI1: u64 = 0x4001_3000;
const CR1: u64 = SPI1;
const TSIZE: u64 = SPI1 + 4;
const CFG1: u64 = SPI1 + 8;
const CFG2: u64 = SPI1 + 12;
const SR: u64 = SPI1 + 0x14;
const EOT: u64 = 1 << 3;
const TXDR: u64 = SPI1 + 0x20;
const RXDR: u64 = SPI1 + 0x30;
const MASTER: u64 = 1 << 26 | 1 << 22; // SSM, MASTER
const ENABLE: u64 = 1 << 12 | 1; // SSI, SPE
const CSTART: u64 = 1 << 9;

fn board(per_edge: bool) -> (Machine, Arc<St77xx>) {
    let entry = catalog::machine("stm32h753").unwrap();
    let mut source = entry.source.replace(
        r#"link = "transactional", bus = spi1-bus"#,
        r#"link = "wired""#,
    );
    source.insert_str(
        source.rfind('}').unwrap(),
        r#"
        object lcd "sitronix.st77xx" { interface = "spi4" }
        wire spi1.sck -> lcd.sck
        wire spi1.mosi -> lcd.mosi
        wire lcd.miso -> spi1.miso
        wire gpioa.p15 -> lcd.cs
        wire gpioe.p15 -> lcd.dc
    "#,
    );
    let panels = Arc::new(Captured::new());
    let kept = Arc::clone(&panels);
    let mut opts = catalog::build_options().unwrap();
    opts.bindings.replace("sitronix.st77xx", move |props| {
        let panel = Arc::new(St77xx::new(props)?);
        kept.push(&panel);
        Ok(panel)
    });
    opts.bindings.replace("stm32.spi-h7", move |props| {
        let spi = Arc::new(Stm32SpiH7::new(props)?);
        spi.deliver_per_edge(per_edge);
        Ok(spi)
    });
    // Stack at the top of DTCM, reset vector to a branch to itself.
    opts.realize
        .media
        .insert("firmware", vec![0, 0, 2, 0x20, 9, 0, 0, 8, 0xfe, 0xe7]);
    let m = rsemu_core::machine::build(entry.name, &source, &catalog::registry().unwrap(), &opts)
        .unwrap();
    write(&m, RCC + 0xd8, 1 << 1); // DMA2
    write(&m, RCC + 0xe0, 0x11); // GPIOA and GPIOE
    write(&m, RCC + 0xf0, 1 << 12); // SPI1
    write(&m, GPIOA + BSRR, 1 << 15); // CS high before enabling the output
    write(&m, GPIOA, 0x6bff_ffff); // PA15 output
    write(&m, GPIOE, 0x7fff_ffff); // PE15 output
    write(&m, GPIOA + BSRR, 1 << 31); // select
    (m, panels.take().unwrap())
}

fn write(m: &Machine, addr: u64, value: u64) {
    m.space("mem")
        .unwrap()
        .write(addr, Width::U32, value, MemAttrs::DEFAULT)
        .unwrap();
}

fn read(m: &Machine, addr: u64) -> u64 {
    m.space("mem")
        .unwrap()
        .read(addr, Width::U32, MemAttrs::DEBUG)
        .unwrap()
}

fn finish(m: &mut Machine) -> u64 {
    let mut rounds = 0;
    while read(m, SR) & EOT == 0 {
        m.run_quantum().unwrap();
        rounds += 1;
        assert!(rounds <= 20 * BYTES, "SPI1 did not finish");
    }
    rounds
}

/// One full-duplex byte. Leave CS asserted between command and data.
fn byte(m: &mut Machine, data: bool, tx: u8) -> u8 {
    write(m, GPIOE + BSRR, if data { 1 << 15 } else { 1 << 31 });
    write(m, TSIZE, 1);
    write(m, CFG1, 7);
    write(m, CFG2, MASTER);
    write(m, CR1, ENABLE);
    let mem = m.space("mem").unwrap();
    mem.write(TXDR, Width::U8, u64::from(tx), MemAttrs::DEFAULT)
        .unwrap();
    write(m, CR1, ENABLE | CSTART);
    finish(m);
    let rx = m
        .space("mem")
        .unwrap()
        .read(RXDR, Width::U8, MemAttrs::DEFAULT)
        .unwrap();
    write(m, SPI1 + 0x18, EOT | 1 << 4); // IFCR, EOTC and TXTFC
    write(m, CR1, 0);
    rx as u8
}

fn start_row(per_edge: bool) -> (Machine, Arc<St77xx>) {
    let (mut m, panel) = board(per_edge);
    byte(&mut m, false, COLMOD);
    byte(&mut m, true, COLMOD_16BIT);
    byte(&mut m, false, RDDCOLMOD);
    assert_eq!(byte(&mut m, true, 0), 0); // dummy
    assert_eq!(byte(&mut m, true, 0), COLMOD_16BIT);
    byte(&mut m, false, RAMWR);
    write(&m, GPIOE + BSRR, 1 << 15); // data
    for i in (0..BYTES).step_by(4) {
        write(&m, TX + i, 0x1f00_00f8); // RGB565 red, blue
    }
    write(&m, 0x4002_0800 + 4 * 12, 38); // DMAMUX1 channel 12, SPI1_TX
    write(&m, DMA2_S4 + 4, BYTES);
    write(&m, DMA2_S4 + 8, TXDR);
    write(&m, DMA2_S4 + 12, TX);
    write(&m, DMA2_S4, 1 << 10 | 1 << 6 | 1); // MINC, memory to peripheral, EN
    write(&m, TSIZE, BYTES);
    write(&m, CFG1, 7 | 1 << 15); // 8-bit frames, TXDMAEN
    write(&m, CFG2, MASTER | 1 << 17); // transmit only
    write(&m, CR1, ENABLE);
    write(&m, CR1, ENABLE | CSTART);
    (m, panel)
}

fn check_row(m: &Machine, panel: &St77xx) {
    assert_eq!(read(m, DMA2_S4 + 4), 0);
    assert_ne!(read(m, SR) & EOT, 0);
    assert_eq!(read(m, SR) >> 16, 0); // CTSIZE
    for x in 0..240 {
        let expected = if x % 2 == 0 { [62, 0, 0] } else { [0, 0, 62] };
        assert_eq!(panel.memory_pixel(x, 0), Some(expected), "x = {x}");
    }
}

fn transfer(per_edge: bool) -> (GlobalTime, u64) {
    let (mut m, panel) = start_row(per_edge);
    let start = m.now();
    let rounds = finish(&mut m);
    check_row(&m, &panel);
    (m.now().saturating_sub(start), rounds)
}

#[test]
fn a_wired_row_reaches_the_panel_on_time_in_fewer_rounds() {
    let (elapsed, edges) = transfer(true);
    let (time, frames) = transfer(false);
    assert_eq!(time, elapsed);
    // At reset SPI1 runs at 64 MHz divided by two, 250 ns per byte.
    assert_eq!(elapsed.as_nanos_nearest(), BYTES * 250);
    println!("edge rounds {edges}, frame rounds {frames}, elapsed {elapsed:?}");
    assert!(frames * 10 < edges);
}

// Separate entry points for Callgrind. Run at normal machine speed without
// reading the status register or forcing all devices to sync each round.
fn uninterrupted(per_edge: bool) {
    let (mut m, panel) = start_row(per_edge);
    // One extra nanosecond covers fixed-point rounding at the last edge.
    m.run_for(GlobalTime::from_nanos(BYTES * 250 + 1)).unwrap();
    check_row(&m, &panel);
}

#[test]
fn uninterrupted_per_edge() {
    uninterrupted(true);
}

#[test]
fn uninterrupted_automatic() {
    uninterrupted(false);
}
