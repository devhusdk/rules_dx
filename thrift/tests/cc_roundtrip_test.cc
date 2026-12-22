#include <cmath>
#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include <thrift/protocol/TBinaryProtocol.h>
#include <thrift/transport/TBufferTransports.h>

#include "color_types.h"
#include "common_types.h"
#include "shape_types.h"

namespace {

constexpr double kOriginX = 1.5;
constexpr double kOriginY = -2.0;
constexpr double kTolerance = 1e-9;

bool Near(double actual, double expected) {
  return std::fabs(actual - expected) <= kTolerance;
}

bool round_trip() {
  using apache::thrift::protocol::TBinaryProtocol;
  using apache::thrift::transport::TMemoryBuffer;

  dx::api::Shape shape;
  shape.name = "circle";
  shape.origin.x = kOriginX;
  shape.origin.y = kOriginY;
  shape.tint = dx::api::Color::BLUE;

  const auto buffer = std::make_shared<TMemoryBuffer>();
  TBinaryProtocol output(buffer);
  shape.write(&output);

  dx::api::Shape read;
  TBinaryProtocol input(buffer);
  read.read(&input);
  return read.name == "circle" && Near(read.origin.x, kOriginX) &&
         Near(read.origin.y, kOriginY) && read.tint == dx::api::Color::BLUE;
}

} // namespace

int main() {
  try {
    if (round_trip()) {
      return EXIT_SUCCESS;
    }
    std::cerr << "round trip mismatch\n";
  } catch (const std::exception &error) {
    std::cerr << "round trip failed: " << error.what() << '\n';
  } catch (...) {
    std::cerr << "round trip failed\n";
  }
  return EXIT_FAILURE;
}
