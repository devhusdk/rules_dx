#include "native_cpp/shapes.h"

#include <cassert>

int main() {
  assert(Area("square") == kSquareArea);
  assert(Area("triangle") == kTriangleArea);
  assert(Area("unknown") == kUnknownArea);
  return 0;
}
