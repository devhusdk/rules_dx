// Foreign C++ solo test: handwritten owner via pinned GoogleTest v1.18.0.
#include <gtest/gtest.h>

#include "cc/tests/fixtures/adopt_cpp/solo/pure.h"

namespace {

constexpr long kCxx17 = 201703L;

static_assert(__cplusplus >= kCxx17, "GoogleTest v1.18.0 requires C++17");

TEST(PureTest, Adds) {
  EXPECT_EQ(Add(2, 3), 5);
  EXPECT_EQ(Add(-1, 1), 0);
}

} // namespace
