#include <exception>

#include "greet.hpp"

int main() {
  try {
    return dx_greet_static("a").empty() ? 1 : 0;
  } catch (const std::exception &) {
    return 1;
  }
}
