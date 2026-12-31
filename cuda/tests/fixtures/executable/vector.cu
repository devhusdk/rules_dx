#include "cuda/tests/fixtures/executable/vector.h"

#include <cstddef>
#include <vector>

std::ptrdiff_t dx_vector_edit(int *last) {
  std::vector<int> values = {1, 2, 3, 4};
  const std::vector<int> more = {4, 2};
  values.insert(values.cend() - 1, more.begin(), more.end());
  values.erase(values.cend() - 1);
  *last = values.back();
  return values.cend() - values.begin();
}
