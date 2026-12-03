#include "cc/tests/fixtures/shared/greet.h"

namespace {

constexpr int kExpectedSum = 5;

} // namespace

int main() { return dx_greet_add(2, 3) == kExpectedSum ? 0 : 1; }
