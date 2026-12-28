#ifndef DX_OCAML_TESTS_STUBS_H
#define DX_OCAML_TESTS_STUBS_H

#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <stdint.h>

intptr_t dx_stubs_add_one(intptr_t number);

CAMLprim value dx_stubs_add_one_boxed(value number);

CAMLprim value dx_stubs_twice(value number);

#endif
