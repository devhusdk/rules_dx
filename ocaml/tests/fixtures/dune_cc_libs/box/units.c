#include "ocaml/tests/fixtures/dune_cc_libs/box/units.h"

#ifdef __linux__
#include <mqueue.h>
#endif

enum { BOX = 200 };

long dx_box_grams(void) {
#ifdef __linux__
  if (mq_close((mqd_t)-1) == 0) {
    return 0;
  }
#endif
  return BOX;
}
