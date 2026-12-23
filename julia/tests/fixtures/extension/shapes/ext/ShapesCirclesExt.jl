module ShapesCirclesExt

using Circles: Circle
using Shapes: Shapes

Shapes.area(circle::Circle) = pi * circle.radius^2

end
