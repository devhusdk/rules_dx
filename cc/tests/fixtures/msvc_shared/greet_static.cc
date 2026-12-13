#include "greet.hpp"

#include <string>

std::string dx_greet_static(const std::string &name) {
  std::string greeting = "hello " + name;
  greeting += dx_greet_static_suffix();
  return greeting;
}
