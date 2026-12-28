#![no_std]

pub mod accounts;
pub mod config;
pub mod launcher;
pub mod local_wire;
pub mod session;

#[cfg(horizon_wiiu_cafe)]
mod cafe;
#[cfg(horizon_wiiu_cafe)]
pub mod canvas;
#[cfg(horizon_wiiu_hosted)]
mod hosted;
#[cfg(all(horizon_wiiu_cafe, not(horizon_wiiu_hosted)))]
mod mock;

#[cfg(horizon_wiiu_unified_launcher)]
#[panic_handler]
fn unified_panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const ACCEPT: u32 = 4;
pub const BACK: u32 = 8;
pub const LEFT: u32 = 16;
pub const RIGHT: u32 = 32;
pub const ZL: u32 = 64;
pub const ZR: u32 = 128;
pub const BUTTON_Y: u32 = 256;
