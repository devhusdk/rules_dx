#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include "avro/tests/shape_avsc_cc.hh"
#include <avro/Decoder.hh>
#include <avro/Encoder.hh>
#include <avro/Specific.hh>
#include <avro/Stream.hh>

namespace {

constexpr int kShapeId = 7;

int Run() {
  dx_test::Shape shape;
  shape.name = "circle";
  shape.base.id = kShapeId;

  const std::unique_ptr<avro::OutputStream> out = avro::memoryOutputStream();
  const avro::EncoderPtr encoder = avro::binaryEncoder();
  encoder->init(*out);
  avro::encode(*encoder, shape);
  encoder->flush();

  const std::unique_ptr<avro::InputStream> input =
      avro::memoryInputStream(*out);
  const avro::DecoderPtr decoder = avro::binaryDecoder();
  decoder->init(*input);
  dx_test::Shape shape2;
  avro::decode(*decoder, shape2);

  if (shape2.name != "circle" || shape2.base.id != kShapeId) {
    std::cerr << "roundtrip mismatch\n";
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}

} // namespace

int main() {
  try {
    return Run();
  } catch (const std::exception &error) {
    std::cerr << error.what() << "\n";
    return EXIT_FAILURE;
  }
}
