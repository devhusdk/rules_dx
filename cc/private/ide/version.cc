#include <iostream>

int main() {
#ifdef __VERSION__
  std::cout << __VERSION__ << '\n';
#else
  std::cout << "unknown compiler" << '\n';
#endif
  return 0;
}
