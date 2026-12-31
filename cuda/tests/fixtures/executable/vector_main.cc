#include <cstdio>
#include <exception>
#include <iostream>

#include "cuda/tests/fixtures/executable/vector.h"

int main() {
  try {
    int last = 0;
    const auto size = dx_vector_edit(&last);
    std::cout << "vector size=" << size << " last=" << last << '\n';
    return 0;
  } catch (const std::exception &error) {
    (void)std::fputs(error.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
