#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include "avro/tests/fixtures/chain/a/point.hh"
#include "avro/tests/fixtures/chain/b/point.hh"
#include "avro/tests/fixtures/chain/c/path.hh"
#include <avro/Decoder.hh>
#include <avro/Encoder.hh>
#include <avro/Specific.hh>
#include <avro/Stream.hh>

namespace {

constexpr int kStartX = 3;
constexpr int kEndX = -4;
constexpr int kEndZ = 5;

int Run() {
  dx_chain::a::Point start;
  start.x = kStartX;

  dx_chain::b::Point end;
  end.flat.x = kEndX;
  end.z = kEndZ;

  dx_chain::c::Path path;
  path.start = start;
  path.end.set_Point(end);

  const std::unique_ptr<avro::OutputStream> out = avro::memoryOutputStream();
  const avro::EncoderPtr encoder = avro::binaryEncoder();
  encoder->init(*out);
  avro::encode(*encoder, path);
  encoder->flush();

  const std::unique_ptr<avro::InputStream> input =
      avro::memoryInputStream(*out);
  const avro::DecoderPtr decoder = avro::binaryDecoder();
  decoder->init(*input);
  dx_chain::c::Path decoded;
  avro::decode(*decoder, decoded);

  if (decoded.start.x != kStartX || decoded.end.is_null()) {
    std::cerr << "path mismatch\n";
    return EXIT_FAILURE;
  }
  const dx_chain::b::Point decoded_end = decoded.end.get_Point();
  if (decoded_end.flat.x != kEndX || decoded_end.z != kEndZ) {
    std::cerr << "imported point mismatch\n";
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
