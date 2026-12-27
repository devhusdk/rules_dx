module linked
  use, intrinsic :: iso_c_binding, only: c_int
  implicit none (type, external)
  private
  public :: linked_answer
  interface
    function dx_c_add(left, right) result(total) bind(c)
      import :: c_int
      implicit none (type, external)
      integer(c_int), value :: left
      integer(c_int), value :: right
      integer(c_int) :: total
    end function dx_c_add
  end interface
contains
  integer function linked_answer() result(answer)
    answer = int(dx_c_add(2_c_int, 3_c_int))
  end function linked_answer
end module linked
