pub fn answer() -> u32 {
    42
}

#[cfg(test)]
mod tests {
    answer_tests!(41, 42);
}
