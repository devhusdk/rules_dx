#include <exception>
#include <iostream>

#include "greet.h"

int main() {
  try {
    std::cout << greet("world") << '\n';
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
  return 0;
}
