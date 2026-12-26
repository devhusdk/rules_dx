use shop_model::Model;

pub struct App(pub Model);

#[cfg(test)]
mod tests {
    #[test]
    fn samples_are_one() {
        assert_eq!(samples::sample(), 1);
    }
}
