module unset_result
  implicit none (type, external)
  private
  public :: answer
contains
  integer function answer() result(r)
  end function answer
end module unset_result
