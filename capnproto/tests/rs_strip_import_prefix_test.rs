#[cfg(test)]
mod tests {
    use capnp::message::{Builder, ReaderOptions};
    use capnp::serialize::{read_message, write_message};
    use stripped_example_rs::calculator_capnp::request;
    use stripped_mp_rs::proxy_capnp::context;
    use stripped_unit_rs::unit_capnp::Unit;

    #[test]
    fn a_request_round_trips_through_the_crates_of_stripped_schemas() {
        let mut message = Builder::new_default();
        {
            let mut request = message.init_root::<request::Builder<'_>>();
            request.reborrow().init_context().init_thread().set_id(7);
            request.set_unit(Unit::Second);
        }
        let mut bytes = Vec::new();
        write_message(&mut bytes, &message).expect("write");

        let reader = read_message(&*bytes, ReaderOptions::new()).expect("read");
        let request = reader.get_root::<request::Reader<'_>>().expect("root");
        let context: context::Reader<'_> = request.get_context().expect("context");
        assert_eq!(context.get_thread().expect("thread").get_id(), 7);
        assert_eq!(request.get_unit().expect("unit"), Unit::Second);
    }
}
