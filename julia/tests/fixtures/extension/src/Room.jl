module Room

using Floor: floor_area
using Units: SquareMeters
using Wall: wall_area

export surface

function surface(width::Real, depth::Real, height::Real)
    floors = floor_area(width, depth)
    walls = [wall_area(width, height), wall_area(depth, height)]
    return SquareMeters(2 * (floors.value + sum(wall -> wall.value, walls)))
end

end
