module upper
  implicit none (type, external)
  private
  public :: upper_answer
contains
  integer function upper_answer() result(answer)
    answer = 3
  end function upper_answer
end module upper
