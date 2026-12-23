module Floor

using Shapes: area
using Units: Meters

export floor_area

floor_area(width::Real, depth::Real) = area(Meters(width), Meters(depth))

end
