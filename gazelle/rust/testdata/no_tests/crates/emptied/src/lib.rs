pub fn answer() -> u32 {
    42
}

#[cfg(test)]
mod helpers {
    pub(crate) fn want() -> u32 {
        42
    }
}
