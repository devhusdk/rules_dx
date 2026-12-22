#include <capnp/message.h>

#include <cstdint>
#include <cstdlib>
#include <iostream>

#include "capnproto/tests/fixtures/closure/leaf.capnp.h"
#include "capnproto/tests/fixtures/dup/b/pair.capnp.h"

namespace {

constexpr std::uint32_t kId = 7;
constexpr std::uint32_t kX = 1;
constexpr std::uint32_t kY = 2;

bool ReadsChain() {
  capnp::MallocMessageBuilder message;
  message.initRoot<Leaf>().initTop().initBase().setId(kId);
  return message.getRoot<Leaf>().asReader().getTop().getBase().getId() == kId;
}

bool ReadsSameNamedImports() {
  capnp::MallocMessageBuilder message;
  auto pair = message.initRoot<Pair>();
  pair.initOther().setX(kX);
  pair.initOwn().setY(kY);
  const auto read = pair.asReader();
  return read.getOther().getX() == kX && read.getOwn().getY() == kY;
}

} // namespace

int main() {
  if (!ReadsChain() || !ReadsSameNamedImports()) {
    std::cerr << "relative import mismatch\n";
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}
