program fpm_package_test
  use fixed, only: fixed_answer
  use flat, only: flat_answer
  use linked, only: linked_answer
  use scaled, only: scaled_answer
  use upper, only: upper_answer
  implicit none (type, external)
  if (flat_answer() /= 1) error stop "flat is wrong"
  if (fixed_answer() /= 2) error stop "fixed is wrong"
  if (upper_answer() /= 3) error stop "upper is wrong"
  if (scaled_answer() /= 9) error stop "scaled is wrong"
  if (linked_answer() /= 5) error stop "linked is wrong"
end program fpm_package_test
