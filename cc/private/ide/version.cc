#include <cstdio>

int main() {
#ifdef __VERSION__
  std::puts(__VERSION__);
#else
  std::puts("unknown compiler");
#endif
  return 0;
}
