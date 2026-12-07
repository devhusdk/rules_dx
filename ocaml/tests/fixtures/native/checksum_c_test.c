#include <stdint.h>
#include <stdio.h>

#include "ocaml/tests/fixtures/ocaml_app/checksum/native/checksum.h"

static const intptr_t FNV_BASIS = 2166136261;
static const intptr_t EXPECTED_HASH = 0xe40c292c;

int main(void) {
  const intptr_t hash = dx_checksum_step(FNV_BASIS, 'a');
  if (hash != EXPECTED_HASH) {
    (void)fputs("dx_checksum_step('a') returned a wrong hash\n", stderr);
    return 1;
  }
  return 0;
}
