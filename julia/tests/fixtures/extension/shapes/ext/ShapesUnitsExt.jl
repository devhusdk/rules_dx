module ShapesUnitsExt

using Shapes: Shapes
using Units: Meters, SquareMeters

function Shapes.area(width::Meters, height::Meters)
    return SquareMeters(Shapes.area(width.value, height.value))
end

end
