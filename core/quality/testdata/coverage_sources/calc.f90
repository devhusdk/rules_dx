module calc
  implicit none (type, external)
  private
  public :: clamp
contains
  integer function clamp(value, low, high) result(bounded)
    integer, intent(in) :: value, low, high
    if (value < low) then
      bounded = low
    else if (value > high) then
      bounded = high
    else
      bounded = value
    end if
  end function clamp
end module calc
