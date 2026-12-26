/** @file shapes.h
 *  Shapes. */
#ifndef SHAPES_H
#define SHAPES_H

#include <cstdint>

/** Name of a shape. */
#define SHAPES_NAME(shape) #shape

extern "C" {

/** A point.
 */
typedef struct point {
  int x; /**< Horizontal. */
  int y; /**< Vertical. */
} point;

/** Area of a circle.
 * @param radius The radius.
 * @return The area.
 */
double circle_area(double radius);

/** Undocumented-return add. */
int add(int a, int b);

typedef unsigned long shape_id;
}

namespace geo {
/** Maximum number of shapes. */
inline constexpr int kShapesMax = 64;

/** Kind of a shape. */
enum class ShapeKind : std::uint8_t {
  kCircle = 1, /**< A circle. */
  kSquare = 2  /**< A square. */
};

/** A shape. */
class Shape {
public:
  /** Make one. @param k kind */
  explicit Shape(ShapeKind k);
  Shape(const Shape &) = delete;
  Shape &operator=(const Shape &) = delete;
  Shape(Shape &&) = delete;
  Shape &operator=(Shape &&) = delete;
  virtual ~Shape() = default;
  /** Area. @return area */
  [[nodiscard]] virtual double area() const = 0;

private:
  ShapeKind kind;
};
} // namespace geo
#endif
