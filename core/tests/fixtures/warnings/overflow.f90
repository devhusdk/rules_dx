module overflow
  implicit none (type, external)
  private
  public :: answer
contains
  integer(1) function answer() result(r)
    r = int(300, kind=1)
  end function answer
end module overflow
