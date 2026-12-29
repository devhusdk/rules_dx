#[cfg(test)]
mod tests {
    use choices_rs::choices::{Choices, Early, Late};
    use std::collections::{BTreeMap, BTreeSet};
    use thrift::protocol::{TBinaryInputProtocol, TBinaryOutputProtocol, TSerializable as _};
    use thrift::transport::TBufferChannel;

    #[test]
    fn containers_of_a_union_round_trip_in_both_orders_of_declaration() {
        let early = [Early::Number(7), Early::Word("early".to_owned())];
        let late = [Late::Number(9), Late::Word("late".to_owned())].map(Box::new);
        let written = Choices {
            early_list: Some(early.to_vec()),
            early_set: Some(BTreeSet::from(early.clone())),
            early_values: Some(BTreeMap::from([
                (1, early[0].clone()),
                (2, early[1].clone()),
            ])),
            early_keys: Some(BTreeMap::from([
                (early[0].clone(), 1),
                (early[1].clone(), 2),
            ])),
            late_list: Some(late.to_vec()),
            late_set: Some(BTreeSet::from(late.clone())),
            late_values: Some(BTreeMap::from([(1, late[0].clone()), (2, late[1].clone())])),
            late_keys: Some(BTreeMap::from([(late[0].clone(), 1), (late[1].clone(), 2)])),
            pairs: Some(BTreeMap::from([
                (early[0].clone(), late[0].clone()),
                (early[1].clone(), late[1].clone()),
            ])),
        };
        let mut channel = TBufferChannel::with_capacity(0, 1024);
        written
            .write_to_out_protocol(&mut TBinaryOutputProtocol::new(&mut channel, true))
            .expect("write");
        let bytes = channel.write_bytes();
        let mut input = TBufferChannel::with_capacity(bytes.len(), 0);
        let _readable = input.set_readable_bytes(&bytes);
        let read = Choices::read_from_in_protocol(&mut TBinaryInputProtocol::new(&mut input, true))
            .expect("read");
        assert_eq!(read, written);
    }
}
