#include "ocaml/tests/fixtures/dune_cc_libs/mass/mass.h"

#include "ocaml/tests/fixtures/dune_cc_libs/box/units.h"
#include "ocaml/tests/fixtures/dune_cc_libs/mass/units.h"

long dx_mass_grams(long kilograms) {
  return (kilograms * dx_units_kilo()) + dx_box_grams();
}
