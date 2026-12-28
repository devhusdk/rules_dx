#include <caml/mlvalues.h>
#include <mass.h>

value dx_scale_grams(value kilograms);

value dx_scale_grams(value kilograms) {
  return Val_long(dx_mass_grams(Long_val(kilograms)) + DX_MASS_TARE);
}
