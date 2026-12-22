#include <cstdint>
#include <cstdlib>
#include <exception>
#include <iostream>
#include <memory>

#include <thrift/protocol/TBinaryProtocol.h>
#include <thrift/transport/TBufferTransports.h>

#include "leaf_types.h"

namespace {

constexpr std::int32_t kId = 7;

bool round_trip() {
  using apache::thrift::protocol::TBinaryProtocol;
  using apache::thrift::transport::TMemoryBuffer;

  demo::Leaf leaf;
  leaf.top.base.id = kId;

  const auto buffer = std::make_shared<TMemoryBuffer>();
  TBinaryProtocol output(buffer);
  leaf.write(&output);

  demo::Leaf read;
  TBinaryProtocol input(buffer);
  read.read(&input);
  return read.top.base.id == kId;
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
