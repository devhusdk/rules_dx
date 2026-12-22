module Wall

using Shapes: area
using Units: Meters

export wall_area

wall_area(width::Real, height::Real) = area(Meters(width), Meters(height))

end
