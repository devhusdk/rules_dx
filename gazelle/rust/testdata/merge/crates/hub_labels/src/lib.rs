pub fn roll() -> u8 {
    rand::random()
}

pub fn parse(s: &str) -> bool {
    json::from_str::<json::Value>(s).is_ok()
}

#[cfg(test)]
mod tests;
