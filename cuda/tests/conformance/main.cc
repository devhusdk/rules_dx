#include <exception>
#include <iostream>

#include "cuda/tests/conformance/greet.h"

int main() {
  try {
    std::cout << greet("world") << '\n';
    return 0;
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
}
