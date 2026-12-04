#include <cstdlib>
#include <cstring>

#include "greeting.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

int main() {
  DX_CHECK(std::strcmp(consumer_cc::greeting(), "Hello from the consumer cc") ==
         0);
  return 0;
}
