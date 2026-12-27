module Circles

using Shapes: Shapes

export Circle, circle_area

struct Circle
    radius::Float64
end

circle_area(radius::Real) = Base.invokelatest(Shapes.area, Circle(radius))

end
