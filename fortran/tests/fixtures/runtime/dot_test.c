#include <stdio.h>

double dx_dot(int count, const double *lhs, const double *rhs);

int main(void) {
  const double lhs[3] = {1.0, 2.0, 3.0};
  const double rhs[3] = {4.0, 5.0, 6.0};
  const double expected = 4.0 + 10.0 + 18.0;
  const double total = dx_dot(3, lhs, rhs);
  if (total < expected || total > expected) {
    (void)fprintf(stderr, "dx_dot returned %f\n", total);
    return 1;
  }
  return 0;
}
