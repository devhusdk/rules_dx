#pragma once

#include <string_view>

constexpr double kSquareArea = 4.0;
constexpr double kTriangleArea = 2.0;
constexpr double kUnknownArea = 0.0;

double Area(std::string_view shape) noexcept;
