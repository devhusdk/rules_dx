#include <cstdint>

extern "C" std::int32_t swift_add(std::int32_t a, std::int32_t b);

int main() {
  constexpr std::int32_t kLeft = 2;
  constexpr std::int32_t kRight = 3;
  return swift_add(kLeft, kRight) == kLeft + kRight ? 0 : 1;
}
