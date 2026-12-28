program report_test
  use count_cases, only: count_run, runs
  use dx_bench, only: dx_benchmark
  implicit none (type, external)

  character(len=4096) :: directory
  character(len=1024) :: document
  integer :: unit

  runs = 0
  call dx_benchmark("count", count_run, iterations=2, rounds=3)
  if (runs /= 6) error stop "six measured runs with DX_BENCH"

  call get_environment_variable("TEST_UNDECLARED_OUTPUTS_DIR", directory)
  open (newunit=unit, file=trim(directory)//"/dx-bench.json", status="old", action="read")
  read (unit, "(a)") document
  close (unit)
  if (index(document, '{"schema":"dx-bench/v1","results":[{"name":"count","unit":"s",') /= 1) then
    error stop "document start"
  end if
  if (index(document, ',"iterations":6}]}') == 0) error stop "iteration count"

end program report_test
