#include <capnp/message.h>
#include <capnp/serialize.h>

#include <cstdint>
#include <cstdlib>
#include <iostream>

#include "capnproto/tests/fixtures/stripped/example/calculator.capnp.h"
#include "mp/proxy.capnp.h"
#include "unit/unit.capnp.h"

namespace {

constexpr std::uint32_t kThread = 7;

} // namespace

int main() {
  capnp::MallocMessageBuilder builder;
  auto request = builder.initRoot<dx::example::Request>();
  dx::mp::Context::Builder context = request.initContext();
  context.initThread().setId(kThread);
  request.setUnit(dx::unit::Unit::SECOND);

  const auto words = capnp::messageToFlatArray(builder);
  capnp::FlatArrayMessageReader reader(words);
  const auto read = reader.getRoot<dx::example::Request>();
  if (read.getContext().getThread().getId() != kThread ||
      read.getUnit() != dx::unit::Unit::SECOND) {
    std::cerr << "round trip mismatch\n";
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}
