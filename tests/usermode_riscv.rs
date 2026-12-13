//! Exercise the frontend's user-mode and CPU feature forwarding together.
#![cfg(all(feature = "usermode", feature = "cpu-riscv"))]

use std::sync::Arc;

use rsemu_core::exec::{ExitMask, ExitReason, ExitingCore};
use rsemu_cpu_riscv::{Config, Hart, csr::Priv};
use rsemu_usermode::{GuestClock, PAGE_SIZE, Prot, ThreadSet, UserMemory};

/// The user-mode scheduler hands the host a syscall exit and resumes at
/// the next instruction. A second ecall makes a stale PC observable.
#[test]
fn a_scheduled_hart_resumes_after_ecall() -> rsemu_core::Result<()> {
    const TEXT: u64 = 0x1_0000;
    let memory = UserMemory::new(48);
    memory.map_at(TEXT, PAGE_SIZE, Prot::RX, "text")?;
    memory.init_bytes(TEXT, &0x0000_0073_u32.to_le_bytes())?; // ecall
    memory.init_bytes(TEXT + 4, &0x0000_0073_u32.to_le_bytes())?;

    let hart = Arc::new(Hart::new(Config {
        pmp_count: 0,
        ..Config::rv64gc()
    }));
    hart.attach_space(Arc::clone(memory.space()));
    hart.set_pc(TEXT);
    let mut csrs = hart.csrs();
    csrs.priv_mode = Priv::User;
    hart.set_csrs(csrs);
    hart.set_exit_mask(ExitMask::USER);

    let threads = ThreadSet::new(Arc::new(GuestClock::new()));
    let id = threads.insert(hart);
    for pc in [TEXT, TEXT + 4] {
        let stop = threads.run_next().expect("the hart is runnable");
        assert_eq!(stop.thread, id);
        let exit = stop.exit.expect("ecall exits to the host");
        assert_eq!(exit.reason, ExitReason::SYSCALL);
        assert_eq!(exit.pc, pc);
    }
    Ok(())
}
