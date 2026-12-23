mod model;

pub use model::Thing;

pub const README: &str = include_str!("../README.txt");

#[cfg(test)]
mod tests;
