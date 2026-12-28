#include "ocaml/tests/fixtures/stubs/capped.h"

#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <stdint.h>

#include "ocaml/tests/fixtures/stubs/limit.h"

CAMLprim value dx_capped(value number) {
  const intptr_t limit = dx_limit();
  return Long_val(number) > limit ? Val_long(limit) : number;
}
