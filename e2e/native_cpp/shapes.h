#ifndef E2E_NATIVE_CPP_SHAPES_H
#define E2E_NATIVE_CPP_SHAPES_H

#include <string_view>

constexpr double kSquareArea = 4.0;
constexpr double kTriangleArea = 2.0;
constexpr double kUnknownArea = 0.0;

double Area(std::string_view shape) noexcept;

#endif
