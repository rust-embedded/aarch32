//! Generic-timer example for Arm Cortex-R52

#![no_std]
#![no_main]

use aarch32_rt::entry;
use semihosting::println;

/// The entry-point to the Rust application.
///
/// It is called by the start-up code in `aarch32-rt`.
#[entry]
extern "C" fn main() -> ! {
    run_test();
    versatileab::exit(0);
}

#[cfg(not(arm_architecture = "v7-a"))]
fn run_test() {
    println!("Skipping timer test, not Armv7-A")
}

#[cfg(arm_architecture = "v7-a")]
fn run_test() {
    use aarch32_cpu::generic_timer::{El1PhysicalTimer, El1VirtualTimer, GenericTimer};

    versatileab::init();

    let cntfrq = aarch32_cpu::register::Cntfrq::read().0;
    println!("cntfrq = {:.03} MHz", cntfrq as f32 / 1_000_000.0);

    let delay_ticks = cntfrq / 2;

    // SAFETY: This is the first and only time we create the physical timer instance
    // as guaranteed by the atomic flag check above, ensuring exclusive access.
    let mut virtual_timer = unsafe { El1VirtualTimer::new() };
    // SAFETY: This is the first and only time we create the physical timer instance
    // as guaranteed by the atomic flag check above, ensuring exclusive access.
    let mut physical_timer = unsafe { El1PhysicalTimer::new() };

    let physical_timer_ref: &mut dyn GenericTimer = &mut physical_timer;
    let virtual_timer_ref: &mut dyn GenericTimer = &mut virtual_timer;

    for (timer, name) in [
        (physical_timer_ref, "physical"),
        (virtual_timer_ref, "virtual"),
    ] {
        println!("Using {} timer ************************", name);

        println!("Print five, every 100ms...");
        for i in 0..5 {
            println!("i = {}", i);
            timer.delay_ms(100);
        }

        let now = timer.counter();
        println!("Waiting for {} {} ticks to count up...", delay_ticks, name);
        timer.counter_compare_set(now + delay_ticks as u64);
        timer.enable(true);
        while !timer.interrupt_status() {
            core::hint::spin_loop();
        }
        println!("Matched! {}", name);

        println!(
            "Waiting for {} {} ticks to count down...",
            delay_ticks, name
        );
        timer.countdown_set(delay_ticks);
        while !timer.interrupt_status() {
            core::hint::spin_loop();
        }
        println!("{} countdown hit zero!", name,);
    }
}
