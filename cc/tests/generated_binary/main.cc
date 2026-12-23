#include <iostream>

#include "cc/tests/generated_binary/greet.h"

int main() {
  std::cout << "hello " << Subject() << "\n";
  return 0;
}
