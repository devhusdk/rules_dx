#include <cmath>
#include <cstdlib>
#include <exception>
#include <iostream>

#include "flatbuffers/flatbuffer_builder.h"
#include "flatbuffers/tests/fixtures/api/shape_generated.h"
#include "flatbuffers/tests/fixtures/base/common_generated.h"
#include "flatbuffers/verifier.h"

namespace {

constexpr float kOriginX = 1.5F;
constexpr float kOriginY = -2.0F;
constexpr float kTolerance = 1e-6F;

bool Near(float actual, float expected) {
  return std::fabs(actual - expected) <= kTolerance;
}

int Run() {
  flatbuffers::FlatBufferBuilder builder;
  const dx::base::Point origin(kOriginX, kOriginY);
  const auto name = builder.CreateString("circle");
  builder.Finish(dx::api::CreateShape(builder, name, &origin));

  flatbuffers::Verifier verifier(builder.GetBufferPointer(), builder.GetSize());
  if (!dx::api::VerifyShapeBuffer(verifier)) {
    std::cerr << "verifier rejected the buffer\n";
    return EXIT_FAILURE;
  }
  const dx::api::Shape *shape = dx::api::GetShape(builder.GetBufferPointer());
  if (shape->name()->str() != "circle" ||
      !Near(shape->origin()->x(), kOriginX) ||
      !Near(shape->origin()->y(), kOriginY)) {
    std::cerr << "round trip mismatch\n";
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
