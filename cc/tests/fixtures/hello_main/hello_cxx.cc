#include <exception>
#include <iostream>
#include <string>

int main() {
  try {
    const std::string message = "hello from c++";
    std::cout << message << '\n';
  } catch (const std::exception &error) {
    std::cerr << error.what() << '\n';
    return 1;
  }
  return 0;
}
