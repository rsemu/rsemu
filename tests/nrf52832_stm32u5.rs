//! A 254-byte full-duplex exchange between two chips on one board (#251,
//! #252). Nordic SPIM0 clocks the bus. Its EasyDMA and the STM32U5G9's
//! GPDMA1 move both buffers without host assistance after TASKS_START.
//! The same board joins UARTE0 to USART3 on a 1 Mbaud UART link.
//! Register layouts follow the nRF52832 PS v1.4 and STM32 RM0456.

#![cfg(all(feature = "machine-nrf52832", feature = "machine-stm32u5g9-tz"))]

use rsemu::machine::catalog;
use rsemu_core::clock::GlobalTime;
use rsemu_core::machine::{Machine, build};
use rsemu_core::space::MemAttrs;
use rsemu_core::value::Width;

const BOARD: &str = r#"
include "stm32u5g9-tz.machine"
include "nrf52832-chip.machine"

machine "u5-nrf-spi" extends "stm32u5g9-tz" {
  replace object spi1 "stm32.spi-h7" {
    clock = pclk2, variant = "u5", fifo = 16, link = "transactional"
    bus = "ble-spi", slave = true
  }
  osc ble_uartclk = 16000000 Hz
  replace object usart3 "st.usart" {
    clock = ble_uartclk, timing = "brr", variant = "u5", link = "ble-uart", side = "a"
  }
  instance ble = nrf52832(firmware = "ble-fw", link = "ble-uart", spi0 = "ble-spi",
                          spi1 = "ble-spi1", spi2 = "ble-spi2",
                          i2c0 = "ble-i2c0", i2c1 = "ble-i2c1")
}
"#;

const LEN: usize = 254;
const SECURE: MemAttrs = MemAttrs::DEFAULT.with_secure(true).with_privileged(true);
const SPI1: u64 = 0x4001_3000;
const GPDMA1: u64 = 0x4002_0000;
const U5_TX: u64 = 0x3000_1000;
const U5_RX: u64 = 0x3000_1100;
const SPIM0: u64 = 0x4000_3000;
const NRF_TX: u64 = 0x2000_1000;
const NRF_RX: u64 = 0x2000_1100;

// Both CPUs idle in WFI while their peripherals exchange data.
fn idle(stack: u32, flash: u32) -> Vec<u8> {
    let mut image = stack.to_le_bytes().to_vec();
    image.extend_from_slice(&(flash + 9).to_le_bytes());
    image.extend_from_slice(&[0x30, 0xbf, 0xfd, 0xe7]); // wfi / b #-6
    image
}

fn board() -> Machine {
    let mut options = catalog::build_options().unwrap();
    options
        .realize
        .media
        .insert("firmware", idle(0x3003_0000, 0x0c00_0000));
    options.realize.media.insert("ble-fw", idle(0x2001_0000, 0));
    build(
        "u5-nrf-spi.machine",
        BOARD,
        &catalog::registry().unwrap(),
        &options,
    )
    .unwrap()
}

fn arm_slave(m: &Machine, bytes: &[u8]) {
    let mem = m.space("mem").unwrap();
    let write = |at, value| mem.write(at, Width::U32, value, SECURE).unwrap();
    mem.write_bytes(U5_TX, bytes, SECURE).unwrap();
    write(0x4602_0c88, 1); // RCC_AHB1ENR.GPDMA1EN
    write(0x4602_0ca4, 1 << 12); // RCC_APB2ENR.SPI1EN
    write(GPDMA1, 3); // SECCFGR, secure channels 0 and 1
    write(GPDMA1 + 4, 3); // PRIVCFGR
    let channel = |base, increment: u64, request, source, destination| {
        write(base + 0x40, 0x8000_8000 | increment); // secure byte transfers
        write(base + 0x44, request);
        write(base + 0x48, LEN as u64);
        write(base + 0x4c, source);
        write(base + 0x50, destination);
        write(base + 0x14, 1); // CR.EN
    };
    channel(GPDMA1 + 0x50, 1 << 19, 6, SPI1 + 0x30, U5_RX);
    channel(GPDMA1 + 0xd0, 1 << 3, (1 << 10) | 7, U5_TX, SPI1 + 0x20);
    write(SPI1 + 4, LEN as u64); // CR2.TSIZE
    write(SPI1 + 8, (3 << 14) | 7); // 8-bit frames, both DMA requests
    write(SPI1 + 12, 0); // slave, hardware NSS
    write(SPI1, 1); // SPE
}

fn start_master(m: &Machine, bytes: &[u8]) {
    let mem = m.space("ble.mem").unwrap();
    let write = |offset, value| {
        mem.write(SPIM0 + offset, Width::U32, value, MemAttrs::DEFAULT)
            .unwrap()
    };
    mem.write_bytes(NRF_TX, bytes, MemAttrs::DEFAULT).unwrap();
    write(0x500, 7); // ENABLE.SPIM
    write(0x524, 0x8000_0000); // 8 MHz, one byte per microsecond
    write(0x534, NRF_RX);
    write(0x538, LEN as u64);
    write(0x544, NRF_TX);
    write(0x548, LEN as u64);
    write(0x010, 1); // TASKS_START
}

#[test]
fn spim0_clocks_a_full_exchange_through_both_dma_engines() {
    let mut machine = board();
    let mosi: [u8; LEN] = std::array::from_fn(|i| i as u8);
    let miso = mosi.map(|v| !v);
    arm_slave(&machine, &miso);
    machine.run_for(GlobalTime::from_nanos(1_000_000)).unwrap();
    start_master(&machine, &mosi);
    machine.run_for(GlobalTime::from_nanos(100_000)).unwrap();
    let done = machine
        .space("ble.mem")
        .unwrap()
        .read(SPIM0 + 0x53c, Width::U32, MemAttrs::DEBUG)
        .unwrap();
    assert!((1..LEN as u64).contains(&done), "SPIM transfer in progress");
    let mut twin = board();
    twin.load(&machine.save().unwrap()).unwrap();
    // Leave room for one full scheduling round after the last byte so
    // GPDMA can drain RXDR once SPIM no longer schedules any events.
    for m in [&mut machine, &mut twin] {
        m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
    }
    assert_eq!(machine.state_hash().unwrap(), twin.state_hash().unwrap());

    let nrf = machine.space("ble.mem").unwrap();
    let u5 = machine.space("mem").unwrap();
    let mut rx = [0; LEN];
    u5.read_bytes(U5_RX, &mut rx, SECURE).unwrap();
    assert_eq!(rx, mosi, "SPI1 RX via GPDMA1");
    nrf.read_bytes(NRF_RX, &mut rx, MemAttrs::DEFAULT).unwrap();
    assert_eq!(rx, miso, "SPIM0 RX via EasyDMA");
    let sr = u5.read(SPI1 + 0x14, Width::U32, SECURE).unwrap();
    assert_eq!(
        sr & 0x1379,
        0x1018,
        "EOT, TXTF, TXC, no errors or pending RX"
    );
    let end = nrf
        .read(SPIM0 + 0x118, Width::U32, MemAttrs::DEBUG)
        .unwrap();
    assert_eq!(end, 1, "SPIM0 EVENTS_END");
}

#[test]
fn usart3_and_uarte0_exchange_bytes_on_the_board_link() {
    let mut m = board();
    const USART3: u64 = 0x4000_4800;
    const UARTE0: u64 = 0x4000_2000;
    let u5 = m.space("mem").unwrap();
    let write = |at, value| u5.write(at, Width::U32, value, SECURE).unwrap();
    write(0x4602_0c9c, 1 << 18); // RCC_APB1ENR1.USART3EN
    write(USART3 + 0x0c, 16); // BRR, 16 MHz / 16
    write(USART3, 1 | 4 | 8); // UE, RE, TE

    let nrf = m.space("ble.mem").unwrap();
    let uart = |offset, value| {
        nrf.write(UARTE0 + offset, Width::U32, value, MemAttrs::DEFAULT)
            .unwrap()
    };
    uart(0x500, 8); // ENABLE.UARTE
    uart(0x524, 0x1000_0000); // BAUDRATE, 1 Mbaud
    uart(0x56c, 1); // CONFIG.HWFC
    uart(0x534, NRF_RX);
    uart(0x538, 1);
    uart(0x000, 1); // START RX
    nrf.write(NRF_TX, Width::U8, 0xa5, MemAttrs::DEFAULT)
        .unwrap();
    uart(0x544, NRF_TX);
    uart(0x548, 1);
    uart(0x008, 1); // START TX
    write(USART3 + 0x28, 0x5a); // TDR

    m.run_for(GlobalTime::from_nanos(2_000_000)).unwrap();
    let nrf = m.space("ble.mem").unwrap();
    let u5 = m.space("mem").unwrap();
    assert_eq!(nrf.read(NRF_RX, Width::U8, MemAttrs::DEBUG).unwrap(), 0x5a);
    assert_eq!(u5.read(USART3 + 0x24, Width::U32, SECURE).unwrap(), 0xa5);
}
