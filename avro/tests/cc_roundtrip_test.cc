#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include "avro/tests/shapes_cc.hh"
#include <avro/Decoder.hh>
#include <avro/Encoder.hh>
#include <avro/Specific.hh>
#include <avro/Stream.hh>

namespace {

constexpr int kSegmentLength = 7;
constexpr int kRingRadius = 9;

int Run() {
  dx_avro::Point point;
  point.x = 3;
  point.y = -4;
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

  if (point2.x != 3 || point2.y != -4 || segment2.length != kSegmentLength ||
      segment2.label != "edge" || ring2.center.x != 3 || ring2.center.y != -4 ||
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
