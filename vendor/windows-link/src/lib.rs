//! A local copy of windows-link 0.2.1 for this computer's GNU toolchain.
//!
//! The original declares every import as `raw-dylib`, which this toolchain turns into
//! short-format import libraries; mixed with MinGW's own import libraries for the same DLLs
//! the linked program crashed before `main`. Here the functions are plain externs, and the
//! app's build script links MinGW's import libraries (kernel32, user32, ...) instead.
#![no_std]

/// Defines an external function to import.
#[cfg(all(windows, target_arch = "x86"))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim", import_name_type = "undecorated")]
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}

/// Defines an external function to import.
#[cfg(not(all(windows, target_arch = "x86")))]
#[macro_export]
macro_rules! link {
    ($library:literal $abi:literal $($link_name:literal)? fn $($function:tt)*) => (
        extern $abi {
            $(#[link_name=$link_name])?
            pub fn $($function)*;
        }
    )
}
