#include "native_cpp/shapes.h"

#include <string_view>

double Area(std::string_view shape) noexcept {
  if (shape == "square") {
    return 4.0;
  }
  if (shape == "triangle") {
    return 2.0;
  }
  return 0.0;
}
