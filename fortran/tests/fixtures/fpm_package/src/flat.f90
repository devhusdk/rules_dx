module flat
  implicit none (type, external)
  private
  public :: flat_answer
contains
  integer function flat_answer() result(answer)
    answer = 1
  end function flat_answer
end module flat
