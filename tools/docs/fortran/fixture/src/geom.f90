!> Geometry helpers.
module geom
  use, intrinsic :: iso_fortran_env, only: real32
  implicit none(type, external)
  private
  public :: shape_t, area, pi, circle_area, color
  !> The constant pi.
  real(real32), parameter :: pi = 3.14159_real32
  integer, parameter :: hidden_const = 1
  !> A shape.
  type, abstract :: shape_t
    !> Its name.
    character(len=16) :: name = "x"
    integer, private :: secret
  contains
    !> Computes area.
    procedure(area_i), deferred :: area
  end type shape_t
  type, abstract, extends(shape_t) :: sq_t
    real(real32) :: side
  end type sq_t
  abstract interface
    !> area iface
    function area_i(self) result(a)
      import :: shape_t, real32
      implicit none(type, external)
      class(shape_t), intent(in) :: self
      real(real32) :: a
    end function area_i
  end interface
  interface color
    module procedure color_i
  end interface color
contains
  !> Area of a circle.
  !! @param r radius
  pure function circle_area(r) result(a)
    !> Radius.
    real(real32), intent(in) :: r
    real(real32) :: a
    a = pi*r*r
  end function circle_area
  subroutine area(x, y)
    real(real32), intent(in) :: x
    real(real32), intent(out) :: y
    y = x
  end subroutine area
  function color_i(c) result(r)
    integer, intent(in) :: c
    integer :: r
    r = c
  end function color_i
end module geom
