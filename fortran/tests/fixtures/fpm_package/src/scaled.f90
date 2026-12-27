#include "bias.inc"
module scaled
  use, intrinsic :: iso_c_binding, only: c_int
  implicit none (type, external)
  private
  public :: scaled_answer
  interface
    function twice(value) result(doubled) bind(c)
      import :: c_int
      implicit none (type, external)
      integer(c_int), value :: value
      integer(c_int) :: doubled
    end function twice
  end interface
contains
  integer function scaled_answer() result(answer)
    answer = int(twice(int(SCALE, c_int))) + BIAS
  end function scaled_answer
end module scaled
