#include <cstdio>
#include <exception>
#include <iostream>

#include "cuda/tests/conformance/greet.h"

int main() {
  try {
    std::cout << greet("world") << '\n';
    return 0;
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
