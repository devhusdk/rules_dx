#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include "avro/tests/point.hh"
#include "avro/tests/ring.hh"
#include "avro/tests/shape.hh"
#include <avro/Decoder.hh>
#include <avro/Encoder.hh>
#include <avro/Specific.hh>
#include <avro/Stream.hh>

namespace {

constexpr int kSegmentLength = 7;
constexpr int kRingRadius = 9;
constexpr int kPointX = 3;
constexpr int kPointY = -4;

int Run() {
  dx_avro::Point point;
  point.x = kPointX;
  point.y = kPointY;
  dx_avro::Segment segment;
  segment.length = kSegmentLength;
  segment.label = "edge";

  dx_avro::Ring ring;
  ring.center = point;
  ring.radius = kRingRadius;

  const std::unique_ptr<avro::OutputStream> out = avro::memoryOutputStream();
  const avro::EncoderPtr encoder = avro::binaryEncoder();
  encoder->init(*out);
  avro::encode(*encoder, point);
  avro::encode(*encoder, segment);
  avro::encode(*encoder, ring);
  encoder->flush();

  const std::unique_ptr<avro::InputStream> input =
      avro::memoryInputStream(*out);
  const avro::DecoderPtr decoder = avro::binaryDecoder();
  decoder->init(*input);
  dx_avro::Point point2;
  dx_avro::Segment segment2;
  avro::decode(*decoder, point2);
  avro::decode(*decoder, segment2);
  dx_avro::Ring ring2;
  avro::decode(*decoder, ring2);

  if (point2.x != kPointX || point2.y != kPointY ||
      segment2.length != kSegmentLength || segment2.label != "edge" ||
      ring2.center.x != kPointX || ring2.center.y != kPointY ||
      ring2.radius != kRingRadius) {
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
