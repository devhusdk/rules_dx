#include <cstdlib>

#include "gtest/gtest.h"

TEST(EarlyExitTest, ExitsBeforeTheSuiteEnds) {
  if (std::getenv("EXIT_EARLY") != nullptr) {
    std::exit(0);
  }
}
