using Circles: circle_area

got = circle_area(2)
got == 4 * Float64(pi) || error("circle_area(2): got $(repr(got)), want $(4 * Float64(pi))")
