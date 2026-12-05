#include <capnp/message.h>
#include <capnp/serialize.h>

#include <cmath>
#include <cstdlib>
#include <iostream>

#include "capnproto/tests/fixtures/api/kind.capnp.h"
#include "capnproto/tests/fixtures/api/shape.capnp.h"
#include "capnproto/tests/fixtures/base/common.capnp.h"

namespace {

constexpr float kOriginX = 1.5F;
constexpr float kOriginY = -2.0F;
constexpr float kTolerance = 1e-6F;

bool Near(float actual, float expected) {
  return std::fabs(actual - expected) <= kTolerance;
}

} // namespace

int main() {
  capnp::MallocMessageBuilder builder;
  auto shape = builder.initRoot<dx::api::Shape>();
  shape.setName("circle");
  shape.getOrigin().setX(kOriginX);
  shape.getOrigin().setY(kOriginY);
  shape.setKind(dx::api::Kind::SQUARE);

  const auto words = capnp::messageToFlatArray(builder);
  capnp::FlatArrayMessageReader reader(words);
  const auto read = reader.getRoot<dx::api::Shape>();
  if (read.getName() != "circle" || !Near(read.getOrigin().getX(), kOriginX) ||
      !Near(read.getOrigin().getY(), kOriginY) ||
      read.getKind() != dx::api::Kind::SQUARE) {
    std::cerr << "round trip mismatch\n";
    return EXIT_FAILURE;
  }
  return EXIT_SUCCESS;
}
