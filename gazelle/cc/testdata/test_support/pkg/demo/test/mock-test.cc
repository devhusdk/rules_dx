#include "../src/posix.cc"
#include "checks.h"

int main(int argc, char **argv) {
  testing::InitGoogleTest(&argc, argv);
  return RUN_ALL_TESTS();
}

TEST(Posix, Open) { EXPECT_EQ(OpenFile("a"), 1); }
