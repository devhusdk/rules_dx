module count_cases
  implicit none (type, external)
  private

  public :: count_run, runs

  integer, volatile :: runs

contains

  subroutine count_run()
    runs = runs + 1
  end subroutine count_run

end module count_cases
