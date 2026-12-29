program local_defines_test
  implicit none (type, external)
#ifndef DX_PUBLIC
  error stop "defines did not reach the compiler"
#endif
#ifndef DX_LOCAL
  error stop "local_defines did not reach the compiler"
#endif
end program local_defines_test
