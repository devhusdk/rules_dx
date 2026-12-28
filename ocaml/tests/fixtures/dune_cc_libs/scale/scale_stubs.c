#include "scale_stubs.h"

#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <mass.h>

CAMLprim value dx_scale_grams(value kilograms) {
  return Val_long(dx_mass_grams(Long_val(kilograms)) + DX_MASS_TARE);
}
