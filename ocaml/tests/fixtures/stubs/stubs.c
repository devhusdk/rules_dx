#include "ocaml/tests/fixtures/stubs/stubs.h"

#include <caml/memory.h>
#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <stdint.h>

intptr_t dx_stubs_add_one(intptr_t number) { return number + 1; }

CAMLprim value dx_stubs_add_one_boxed(value number) {
  return Val_long(dx_stubs_add_one(Long_val(number)));
}

CAMLprim value dx_stubs_twice(value number) {
  CAMLparam1(number);
  CAMLreturn(Val_long(2 * Long_val(number)));
}
