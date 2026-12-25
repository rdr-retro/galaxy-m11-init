//! Ejecuta código ARM64 dentro de un proceso x86-64.
#![cfg(target_arch = "x86_64")]
#![allow(clippy::missing_safety_doc)]

pub mod cpu;
pub mod interp;
mod jit;
pub mod run;
pub mod simd;
mod x86;

#[cfg(test)]
mod tests;
