module calc
  implicit none (type, external)
  private
  public :: clamp
contains
  integer function clamp(amount, low, high) result(bounded)
    integer, intent(in) :: amount, low, high
    if (amount < low) then
      bounded = low
    else if (amount > high) then
      bounded = high
    else
      bounded = amount
    end if
  end function clamp
end module calc
