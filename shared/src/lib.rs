//! Types shared by the native service and the WebAssembly client.
pub const APP_NAME: &str = "Universal POS";
mod access;
pub use access::*;
mod catalog;
pub use catalog::*;
mod sale;
pub use sale::*;
mod hr;
pub use hr::*;
