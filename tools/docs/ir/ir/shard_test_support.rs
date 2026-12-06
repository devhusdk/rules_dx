//! Helpers shared by the documentation shard tests.

use documentation_ir::decode_shard;
use documentation_ir::proto::{DocIr, Symbol};

/// Decodes the shard whose runfiles path is named by the env var `var`.
#[inline]
pub fn shard(var: &str) -> Result<DocIr, String> {
    use std::fs;
    let path = dx_testing::env_file(var);
    let bytes =
        fs::read(&path).map_err(|error| format!("read the shard {}: {error}", path.display()))?;
    decode_shard(&bytes).map_err(|error| format!("decode the shard {}: {error:?}", path.display()))
}

/// Finds the symbol with the given id, if the shard has one.
#[must_use]
#[inline]
pub fn find<'a>(shard: &'a DocIr, id: &str) -> Option<&'a Symbol> {
    shard.symbols.iter().find(|item| item.id == id)
}

/// Finds the symbol with the given id or reports it as missing.
#[inline]
pub fn symbol<'a>(shard: &'a DocIr, id: &str) -> Result<&'a Symbol, String> {
    find(shard, id).ok_or_else(|| format!("{id} is missing"))
}

/// Lists the ids of every symbol in the shard, in shard order.
#[must_use]
#[inline]
pub fn ids(shard: &DocIr) -> Vec<&str> {
    shard.symbols.iter().map(|item| item.id.as_str()).collect()
}

/// Returns the UTF-8 value of the extension under `key`, if present.
#[inline]
pub fn extension<'a>(symbol: &'a Symbol, key: &str) -> Result<Option<&'a str>, String> {
    use core::str;
    symbol
        .extensions
        .iter()
        .find(|item| item.key == key)
        .map(|err| str::from_utf8(&err.value).map_err(|error| format!("extension {key}: {error}")))
        .transpose()
}

/// Returns the 1-based line of the first fixture line containing `needle`.
#[inline]
pub fn line_of(var: &str, needle: &str) -> Result<u64, String> {
    use std::fs;
    let path = dx_testing::env_file(var);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("read the fixture {}: {error}", path.display()))?;
    let index = text
        .lines()
        .position(|line| line.contains(needle))
        .ok_or_else(|| format!("{needle} is not in the fixture"))?;
    let line = u64::try_from(index).map_err(|error| format!("line of {needle}: {error}"))?;
    Ok(line + 1)
}
