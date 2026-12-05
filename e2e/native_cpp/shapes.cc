#include "native_cpp/shapes.h"

#include <string_view>

double Area(std::string_view shape) noexcept {
  if (shape == "square") {
    return kSquareArea;
  }
  if (shape == "triangle") {
    return kTriangleArea;
  }
  return kUnknownArea;
}
