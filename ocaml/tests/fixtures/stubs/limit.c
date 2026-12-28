#include "ocaml/tests/fixtures/stubs/limit.h"

#include <stdint.h>

enum { LIMIT = 42 };

intptr_t dx_limit(void) { return LIMIT; }
