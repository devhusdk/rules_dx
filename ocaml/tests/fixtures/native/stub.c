#include "ocaml/tests/fixtures/native/stub.h"

#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <stdint.h>

intptr_t dx_add(intptr_t lhs, intptr_t rhs) { return lhs + rhs; }

CAMLprim value dx_add_boxed(value lhs, value rhs) {
  return Val_long(dx_add(Long_val(lhs), Long_val(rhs)));
}
