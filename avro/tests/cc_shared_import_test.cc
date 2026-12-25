#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include "avro/tests/marker.hh"
#include "avro/tests/point.hh"
#include "avro/tests/ring.hh"
#include <avro/Decoder.hh>
#include <avro/Encoder.hh>
#include <avro/Specific.hh>
#include <avro/Stream.hh>

namespace {

constexpr int kPointX = 3;
constexpr int kPointY = -4;

bool IsCenter(const dx_avro::Point &point) {
  return point.x == kPointX && point.y == kPointY;
}

int Run() {
  dx_avro::Ring ring;
  ring.center.x = kPointX;
  ring.center.y = kPointY;

  dx_markers::v1::Marker marker;
  marker.position = ring.center;
  marker.previous.set_Point(ring.center);
  marker.trail.push_back(ring.center);

  const std::unique_ptr<avro::OutputStream> out = avro::memoryOutputStream();
  const avro::EncoderPtr encoder = avro::binaryEncoder();
  encoder->init(*out);
  avro::encode(*encoder, marker);
  encoder->flush();

  const std::unique_ptr<avro::InputStream> input =
      avro::memoryInputStream(*out);
  const avro::DecoderPtr decoder = avro::binaryDecoder();
  decoder->init(*input);
  dx_markers::v1::Marker decoded;
  avro::decode(*decoder, decoded);

  if (!IsCenter(decoded.position) || decoded.previous.is_null() ||
      !IsCenter(decoded.previous.get_Point()) || decoded.trail.size() != 1 ||
      !IsCenter(decoded.trail.front())) {
    std::cerr << "shared type mismatch\n";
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
