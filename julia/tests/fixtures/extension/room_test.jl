using Room: surface
using Units: SquareMeters

got = surface(2, 3, 4)
got == SquareMeters(52.0) ||
    error("surface(2, 3, 4): got $(repr(got)), want SquareMeters(52.0)")
