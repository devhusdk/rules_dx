module dx_bench
  use, intrinsic :: iso_fortran_env, only: error_unit, int64, real64
  implicit none (type, external)
  private

  public :: dx_benchmark, dx_bench_routine

  abstract interface
    subroutine dx_bench_routine()
      implicit none (type, external)
    end subroutine dx_bench_routine
  end interface

  character(len=:), allocatable :: rows

contains

  subroutine dx_benchmark(name, routine, iterations, rounds)
    character(len=*), intent(in) :: name
    procedure(dx_bench_routine) :: routine
    integer, intent(in), optional :: iterations, rounds

    integer :: calls, batches, batch, call_index
    integer(int64) :: start, finish, rate
    real(real64), allocatable :: times(:)
    real(real64) :: mean, stddev

    calls = 100
    batches = 5
    if (present(iterations)) calls = iterations
    if (present(rounds)) batches = rounds
    if (.not. measuring()) then
      calls = 1
      batches = 1
    end if
    if (calls < 1 .or. batches < 1) call stop_with("iterations and rounds must be positive")

    allocate (times(batches))
    do batch = 1, batches
      call system_clock(start, rate)
      do call_index = 1, calls
        call routine()
      end do
      call system_clock(finish)
      times(batch) = real(finish - start, real64)/real(rate, real64)/real(calls, real64)
    end do

    mean = sum(times)/real(batches, real64)
    stddev = 0.0_real64
    if (batches > 1) stddev = sqrt(sum((times - mean)**2)/real(batches - 1, real64))
    call record(name, mean, stddev, calls*batches)
  end subroutine dx_benchmark

  function measuring() result(enabled)
    logical :: enabled
    character(len=1) :: value
    integer :: status

    call get_environment_variable("DX_BENCH", value, status=status)
    enabled = status == 0 .and. value == "1"
  end function measuring

  subroutine record(name, mean, stddev, iterations)
    character(len=*), intent(in) :: name
    real(real64), intent(in) :: mean, stddev
    integer, intent(in) :: iterations

    character(len=:), allocatable :: row
    character(len=32) :: count_text

    write (count_text, "(i0)") iterations
    row = '{"name":"'//escaped(name)//'","unit":"s","mean":'//number(mean)// &
      ',"stddev":'//number(stddev)//',"iterations":'//trim(count_text)//"}"
    if (allocated(rows)) then
      rows = rows//","//row
    else
      rows = row
    end if
    call write_document()
  end subroutine record

  subroutine write_document()
    character(len=:), allocatable :: directory
    character(len=256) :: reason
    integer :: length, status, unit

    call get_environment_variable("TEST_UNDECLARED_OUTPUTS_DIR", length=length, status=status)
    if (status /= 0 .or. length == 0) call stop_with("TEST_UNDECLARED_OUTPUTS_DIR is not set")
    allocate (character(len=length) :: directory)
    call get_environment_variable("TEST_UNDECLARED_OUTPUTS_DIR", directory)
    open (newunit=unit, file=directory//"/dx-bench.json", status="replace", &
          action="write", iostat=status, iomsg=reason)
    if (status /= 0) call stop_with("cannot write dx-bench.json: "//trim(reason))
    write (unit, "(a)") '{"schema":"dx-bench/v1","results":['//rows//"]}"
    close (unit)
  end subroutine write_document

  function number(value) result(text)
    real(real64), intent(in) :: value
    character(len=:), allocatable :: text

    character(len=32) :: buffer

    write (buffer, "(es24.16e3)") value
    text = trim(adjustl(buffer))
  end function number

  function escaped(name) result(text)
    character(len=*), intent(in) :: name
    character(len=:), allocatable :: text

    character(len=6) :: code
    integer :: position

    text = ""
    do position = 1, len(name)
      if (name(position:position) == achar(34) .or. name(position:position) == "\" .or. &
          iachar(name(position:position)) < 32) then
        write (code, "(a, z4.4)") "\u", iachar(name(position:position))
        text = text//code
      else
        text = text//name(position:position)
      end if
    end do
  end function escaped

  subroutine stop_with(message)
    character(len=*), intent(in) :: message

    write (error_unit, "(a)") "dx_bench: "//message
    error stop 1
  end subroutine stop_with

end module dx_bench
