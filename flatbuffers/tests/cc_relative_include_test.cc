#include <cstdint>
#include <cstdlib>
#include <exception>
#include <iostream>

#include "flatbuffers/buffer.h"
#include "flatbuffers/flatbuffer_builder.h"
#include "flatbuffers/tests/fixtures/chain/a_generated.h"
#include "flatbuffers/tests/fixtures/chain/b_generated.h"
#include "flatbuffers/tests/fixtures/chain/c_generated.h"
#include "flatbuffers/tests/fixtures/dup/a/common_generated.h"
#include "flatbuffers/tests/fixtures/dup/b/common_generated.h"
#include "flatbuffers/tests/fixtures/dup/b/pair_generated.h"
#include "flatbuffers/tests/fixtures/multi/one_generated.h"
#include "flatbuffers/tests/fixtures/multi/two_generated.h"

namespace {

constexpr std::int32_t kFirst = 1;
constexpr std::int32_t kSecond = 2;

bool ReadsChain() {
  flatbuffers::FlatBufferBuilder builder;
  const dx::chain::B b{dx::chain::A(kFirst)};
  builder.Finish(dx::chain::CreateC(builder, &b));
  return dx::chain::GetC(builder.GetBufferPointer())->b()->a().x() == kFirst;
}

bool ReadsSameNamedIncludes() {
  flatbuffers::FlatBufferBuilder builder;
  const dx::dup::a::A other(kFirst);
  const dx::dup::b::B own(kSecond);
  builder.Finish(dx::dup::CreatePair(builder, &other, &own));
  const auto *pair = dx::dup::GetPair(builder.GetBufferPointer());
  return pair->other()->x() == kFirst && pair->own()->y() == kSecond;
}

bool ReadsTwoSchemasOfOneLibrary() {
  flatbuffers::FlatBufferBuilder one;
  one.Finish(multi::CreateOne(one, kFirst));
  flatbuffers::FlatBufferBuilder two;
  two.Finish(multi::CreateTwo(two, kSecond));
  return flatbuffers::GetRoot<multi::One>(one.GetBufferPointer())->id() ==
             kFirst &&
         flatbuffers::GetRoot<multi::Two>(two.GetBufferPointer())->id() ==
             kSecond;
}

} // namespace

int main() {
  try {
    if (ReadsChain() && ReadsSameNamedIncludes() &&
        ReadsTwoSchemasOfOneLibrary()) {
      return EXIT_SUCCESS;
    }
    std::cerr << "relative include mismatch\n";
  } catch (const std::exception &error) {
    std::cerr << error.what() << "\n";
  }
  return EXIT_FAILURE;
}
