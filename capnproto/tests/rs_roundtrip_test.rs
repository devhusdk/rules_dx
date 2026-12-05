//! Round-trips a generated Cap'n Proto message through serialization.

#[cfg(test)]
mod tests {
    use api_rs::kind_capnp::Kind;
    use api_rs::shape_capnp::shape;
    use base_rs::common_capnp::point;
    use capnp::message::{Builder, ReaderOptions};
    use capnp::serialize::{read_message, write_message};

    #[test]
    fn shape_round_trips_through_the_generated_crates() {
        let mut message = Builder::new_default();
        {
            let mut builder = message.init_root::<shape::Builder<'_>>();
            builder.set_name("circle");
            let mut origin = builder.reborrow().init_origin();
            origin.set_x(1.5);
            origin.set_y(-2.0);
            builder.set_kind(Kind::Square);
        }
        let mut bytes = Vec::new();
        write_message(&mut bytes, &message).expect("write");

        let reader = read_message(&*bytes, ReaderOptions::new()).expect("read");
        let shape = reader.get_root::<shape::Reader<'_>>().expect("root");
        assert_eq!(
            shape.get_name().expect("name").to_str().expect("utf8"),
            "circle"
        );
        let origin: point::Reader<'_> = shape.get_origin().expect("origin");
        assert_eq!(origin.get_x(), 1.5);
        assert_eq!(origin.get_y(), -2.0);
        assert_eq!(shape.get_kind().expect("kind"), Kind::Square);
    }
}
