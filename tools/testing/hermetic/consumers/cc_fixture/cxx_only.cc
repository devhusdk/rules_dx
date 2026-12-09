#include <string>

namespace {

std::string greet(const std::string &name) { return "hi " + name; }

} // namespace

int main() {
  try {
    return greet("x").empty() ? 1 : 0;
  } catch (...) {
    return 1;
  }
}
