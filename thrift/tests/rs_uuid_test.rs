#[cfg(test)]
mod tests {
    use identifiers::ids::Id;
    use tagged_rs::tagged::Tagged;
    use thrift::protocol::{TBinaryInputProtocol, TBinaryOutputProtocol, TSerializable as _};
    use thrift::transport::TBufferChannel;

    #[test]
    fn uuid_fields_round_trip_through_two_generated_crates() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let other = "ffeeddcc-bbaa-9988-7766-554433221100";
        let tagged = Tagged {
            id: Some(Id {
                value: Some(id.parse().expect("uuid")),
            }),
            others: Some(vec![other.parse().expect("uuid")]),
        };
        let mut channel = TBufferChannel::with_capacity(0, 256);
        tagged
            .write_to_out_protocol(&mut TBinaryOutputProtocol::new(&mut channel, true))
            .expect("write");
        let bytes = channel.write_bytes();
        let mut input = TBufferChannel::with_capacity(bytes.len(), 0);
        let _unused1 = input.set_readable_bytes(&bytes);
        let read = Tagged::read_from_in_protocol(&mut TBinaryInputProtocol::new(&mut input, true))
            .expect("read");
        assert_eq!(read, tagged);
    }
}
