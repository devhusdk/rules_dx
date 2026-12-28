use capnp::message::Builder;
use shapes_thrift_rust::shape::Shape;
use thrift::protocol::TOutputProtocol;

pub fn write(shape: &Shape, out: &mut dyn TOutputProtocol) -> thrift::Result<()> {
    let _message = Builder::new_default();
    shape.write_to_out_protocol(out)
}
