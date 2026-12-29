#include "ocaml/tests/fixtures/dune_cc_libs/mass/mass.h"

#include <stdint.h>

#include "ocaml/tests/fixtures/dune_cc_libs/box/units.h"
#include "ocaml/tests/fixtures/dune_cc_libs/mass/units.h"

intptr_t dx_mass_grams(intptr_t kilograms) {
  return (kilograms * dx_units_kilo()) + dx_box_grams();
}
