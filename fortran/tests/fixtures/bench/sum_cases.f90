module sum_cases
  implicit none (type, external)
  private

  public :: sum_loop, sum_intrinsic

  integer, volatile :: sink

contains

  subroutine sum_loop()
    integer :: i, total

    total = 0
    do i = 1, 1000
      total = total + i
    end do
    sink = total
  end subroutine sum_loop

  subroutine sum_intrinsic()
    integer :: i

    sink = sum([(i, i=1, 1000)])
  end subroutine sum_intrinsic

end module sum_cases
