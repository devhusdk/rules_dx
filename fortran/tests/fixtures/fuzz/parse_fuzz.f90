module parse_fuzz_mod
  use, intrinsic :: iso_c_binding, only: c_int, c_int8_t, c_size_t
  use parse_mod, only: parse
  implicit none (type, external)
  private
contains
  function fuzz_one(bytes, length) result(status) bind(c, name="LLVMFuzzerTestOneInput")
    integer(c_size_t), value :: length
    integer(c_int8_t), intent(in) :: bytes(length)
    integer(c_int) :: status

    call parse(bytes)
    status = 0
  end function fuzz_one
end module parse_fuzz_mod
