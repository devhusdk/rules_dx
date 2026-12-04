//! Parsers for each ecosystem's manifest and lock formats.

/// Parsers for the ansible ecosystem.
pub mod ansible;
/// Parsers for the beam ecosystem.
pub mod beam;
/// Parsers for the cc ecosystem.
pub mod cc;
/// Helpers shared by the per-ecosystem parsers.
pub mod common;
/// Parsers for the dart ecosystem.
pub mod dart;
/// Parsers for the dlang ecosystem.
pub mod dlang;
/// Parsers for the dotnet ecosystem.
pub mod dotnet;
/// Parsers for the fortran ecosystem.
pub mod fortran;
/// Parsers for the go ecosystem.
pub mod go;
/// Parsers for the haskell ecosystem.
pub mod haskell;
/// Parsers for the js ecosystem.
pub mod js;
/// Parsers for the julia ecosystem.
pub mod julia;
/// Parsers for the jvm ecosystem.
pub mod jvm;
/// Parsers for the lua ecosystem.
pub mod lua;
/// Parsers for the ocaml ecosystem.
pub mod ocaml;
/// Parsers for the perl ecosystem.
pub mod perl;
/// Parsers for the php ecosystem.
pub mod php;
/// Parsers for the powershell ecosystem.
pub mod powershell;
/// Parsers for the python ecosystem.
pub mod python;
/// Parsers for the ruby ecosystem.
pub mod ruby;
/// Parsers for the rust ecosystem.
pub mod rust;
/// Parsers for the swift ecosystem.
pub mod swift;
/// Parsers for the zig ecosystem.
pub mod zig;

pub(crate) use common::{lock_packages, normalize_lower, normalize_snake, push_version, put};
