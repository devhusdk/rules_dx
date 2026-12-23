module Tile

using Shapes: area
using Units: Meters

export TILE_AREA

const TILE_AREA = area(Meters(0.5), Meters(0.5))

end
