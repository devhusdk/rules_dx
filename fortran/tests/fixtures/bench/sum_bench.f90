program sum_bench
  use dx_bench, only: dx_benchmark
  use sum_cases, only: sum_intrinsic, sum_loop
  implicit none (type, external)

  call dx_benchmark("sum_loop", sum_loop, iterations=20, rounds=3)
  call dx_benchmark("sum_intrinsic", sum_intrinsic)
end program sum_bench
