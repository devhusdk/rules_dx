#include <cstdlib>
#include <iostream>
#include <memory>

#include <thrift/protocol/TBinaryProtocol.h>
#include <thrift/transport/TBufferTransports.h>

#include "common_types.h"
#include "shape_types.h"

namespace {

bool round_trip() {
  using apache::thrift::protocol::TBinaryProtocol;
  using apache::thrift::transport::TMemoryBuffer;

  dx::api::Shape shape;
  shape.name = "circle";
  shape.origin.x = 1.5;
  shape.origin.y = -2.0;

  const auto buffer = std::make_shared<TMemoryBuffer>();
  TBinaryProtocol output(buffer);
  shape.write(&output);

  dx::api::Shape read;
  TBinaryProtocol input(buffer);
  read.read(&input);
  return read.name == "circle" && read.origin.x == 1.5 && read.origin.y == -2.0;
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
