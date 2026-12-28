module parse_mod
  use, intrinsic :: iso_c_binding, only: c_int8_t
  implicit none (type, external)
  private
  public :: parse
contains
  subroutine parse(bytes)
    integer(c_int8_t), intent(in) :: bytes(:)
    character(len=*), parameter :: magic = "!fuzz"
    integer :: i

    if (size(bytes) < len(magic)) return
    do i = 1, len(magic)
      if (int(bytes(i)) /= iachar(magic(i:i))) return
    end do
    error stop "parse: planted crash"
  end subroutine parse
end module parse_mod
