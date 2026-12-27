#include <cstdlib>
#include <cstring>

#include "consumer_greeting.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

int main() {
  Check(std::strcmp(consumer_cc::greeting(), "Hello from the consumer cc") ==
        0);
  return 0;
}
