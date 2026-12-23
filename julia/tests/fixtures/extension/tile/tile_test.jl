using Tile: TILE_AREA

TILE_AREA.value == 0.25 || error("TILE_AREA: got $(repr(TILE_AREA)), want 0.25")
