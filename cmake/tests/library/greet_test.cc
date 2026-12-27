#include "cmake_greet.h"

int main() {
  constexpr int kGreetingLength = 9;
  return greet_length("dx") == kGreetingLength ? 0 : 1;
}
