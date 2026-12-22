#[cfg(test)]
mod tests {
    use shapes_rs::color::Color;
    use shapes_rs::common::Point;
    use shapes_rs::shape::Shape;
    use thrift::protocol::{TBinaryInputProtocol, TBinaryOutputProtocol, TSerializable as _};
    use thrift::transport::TBufferChannel;

    #[test]
    fn shape_round_trips_through_the_generated_crate() {
        let shape = Shape::new(
            "circle".to_owned(),
            Point::new(Some(1.5f64.into()), Some((-2.0f64).into())),
            Color::BLUE,
        );
        let mut channel = TBufferChannel::with_capacity(0, 256);
        shape
            .write_to_out_protocol(&mut TBinaryOutputProtocol::new(&mut channel, true))
            .expect("write");
        let bytes = channel.write_bytes();
        let mut input = TBufferChannel::with_capacity(bytes.len(), 0);
        let _unused1 = input.set_readable_bytes(&bytes);
        let read = Shape::read_from_in_protocol(&mut TBinaryInputProtocol::new(&mut input, true))
            .expect("read");
        assert_eq!(read.name.as_deref(), Some("circle"));
        assert_eq!(read.tint, Some(Color::BLUE));
        let origin = read.origin.expect("origin");
        assert_eq!(origin.x.map(f64::from), Some(1.5f64));
        assert_eq!(origin.y.map(f64::from), Some(-2.0f64));
    }
}
