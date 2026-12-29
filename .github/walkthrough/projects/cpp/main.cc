#include <cstdio>
#include <exception>

#include "greet.h"

int main() {
  try {
    return std::puts(greet("world").c_str()) < 0 ? 1 : 0;
  } catch (const std::exception &) {
    return 1;
  }
}
