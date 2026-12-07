/// Shapes with an area.
module geometry.shapes;

/// A shape that has an area.
interface Shape
{
    /// The area of the shape.
    ///
    /// Returns: the area
    double area() const;
}

///
@system unittest
{
    class Unit : Shape
    {
        double area() const
        {
            return 1;
        }
    }

    assert(new Unit().area() == 1, "a shape reports its area");
}

/// A circle.
class Circle : Shape
{
    /// The radius.
    double radius;

    /// Makes a circle.
    ///
    /// Params:
    ///     radius = the radius of the circle
    this(double radius)
    {
        this.radius = radius;
    }

    /// The area of the circle.
    ///
    /// Returns: pi times the radius squared
    override double area() const
    {
        return 3.14159 * radius * radius;
    }

    private void scratch() {}
}

///
@system unittest
{
    assert(new Circle(0).area() == 0, "an empty circle has no area");
}

/// The ratio of a circle's circumference to its diameter.
enum pi = 3.14159;

/// Scales a value.
///
/// Params:
///     value = the value to scale
///     factor = the scale, one by default
///
/// Returns: the scaled value
double scale(double value, double factor = 1.0) pure
{
    return value * factor;
}

///
@system unittest
{
    assert(scale(2, 3) == 6, "the value is multiplied by the factor");
}
