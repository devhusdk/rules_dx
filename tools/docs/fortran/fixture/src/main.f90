!> Main program doc
program main
  use, intrinsic :: iso_fortran_env, only: real32
  use geom, only: circle_area
  implicit none(type, external)
  print *, circle_area(1.0_real32)
end program main
