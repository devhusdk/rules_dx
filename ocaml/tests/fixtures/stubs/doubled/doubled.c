#include "ocaml/tests/fixtures/stubs/doubled/doubled.h"

#include <caml/misc.h>
#include <caml/mlvalues.h>

CAMLprim value dx_stubs_doubled(value number) {
  return Val_long(2 * Long_val(number));
}
