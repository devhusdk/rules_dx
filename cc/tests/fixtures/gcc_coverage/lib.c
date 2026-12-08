#include "lib.h"

#ifdef ALT_BUILD
enum { ALT_LIMIT = 100 };
#endif

int covered(int value) {
#ifdef ALT_BUILD
  if (value > ALT_LIMIT) {
    return value;
  }
#endif
  return value + 1;
}

int uncovered(int value) { return value * 2; }
