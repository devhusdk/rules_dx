!> Limits that an included file declares.
module limits
  implicit none(type, external)
  private
  public :: limit

contains

  !> Returns the upper limit.
  pure function limit() result(value)
    integer :: value
#include "limits.inc"
    value = upper
  end function limit

end module limits
