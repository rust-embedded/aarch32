//! Example triggering a prefetch abort exception.

#![no_std]
#![no_main]

use portable_atomic::{AtomicU32, Ordering};

#[cfg(not(any(arm_architecture = "v4t", arm_architecture = "v5te")))]
use aarch32_cpu::register::Ifar;
#[cfg(not(arm_architecture = "v4t"))]
use aarch32_cpu::register::Ifsr;
use aarch32_rt::{entry, exception};
use semihosting::println;
use versatileab as _;

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// The entry-point to the Rust application.
///
/// It is called by the start-up.
#[entry]
extern "C" fn main() -> ! {
    versatileab::init();
    println!("Hello, this is a prefetch abort exception example");

    // A BKPT instruction triggers a Prefetch Abort except when Halting debug-mode is enabled.
    // See p. 2038 of ARMv7-M Architecture Reference Manual

    // trigger an prefetch abort exception, from T32 (Thumb) mode
    bkpt_from_t32();

    println!("Recovered from fault OK!");

    versatileab::exit(0);
}

#[unsafe(naked)]
#[instruction_set(arm::t32)]
extern "C" fn bkpt_from_t32() {
    core::arch::naked_asm!(
        r#"
        bkpt    #0
        bx      lr
        "#
    );
}

#[exception(Undefined)]
extern "C" fn undefined_handler(_addr: usize) -> ! {
    panic!("unexpected undefined exception");
}

#[exception(PrefetchAbort)]
unsafe extern "C" fn prefetch_abort_handler(addr: usize) -> usize {
    println!("prefetch abort occurred");

    #[cfg(not(arm_architecture = "v4t"))]
    {
        let ifsr = Ifsr::read();
        println!("IFSR (Fault Status Register): {:?}", ifsr);
    }
    #[cfg(not(any(arm_architecture = "v4t", arm_architecture = "v5te")))]
    {
        let ifar = Ifar::read();
        println!("IFAR (Faulting Address Register): {:?}", ifar);
    }

    if (addr + 1) == bkpt_from_t32 as extern "C" fn() as usize {
        // note that thumb functions have their LSB set, despite always being a
        // multiple of two - that's how the CPU knows they are written in T32
        // machine code.
        println!("caught bkpt_from_t32");
    } else {
        println!(
            "Bad fault address {:08x} is not {:08x}",
            addr, bkpt_from_t32 as extern "C" fn() as usize
        );
    }

    let counter = COUNTER.load(Ordering::Relaxed);
    COUNTER.store(counter + 1, Ordering::Relaxed);
    match counter {
        0 => {
            // first time, huh?
            // go back and do it again
            println!("Doing it again");
            addr
        }
        1 => {
            // second time, huh?
            // go back but skip the instruction
            println!("Skipping instruction");
            addr + 2
        }
        _ => {
            // we've faulted thrice - time to quit
            panic!("prefetch_handler called too often");
        }
    }
}

#[exception(DataAbort)]
extern "C" fn data_abort_handler(_addr: usize) -> ! {
    panic!("unexpected data abort exception");
}
