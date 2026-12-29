#include <exception>

#include "greet.h"

int main() {
  try {
    return greet("world") == "hello world" ? 0 : 1;
  } catch (const std::exception &) {
    return 1;
  }
}
