#ifndef DX_OCAML_STUB_H
#define DX_OCAML_STUB_H

#include <caml/misc.h>
#include <caml/mlvalues.h>
#include <stdint.h>

/* Called from OCaml as an unboxed, untagged native external. */
intptr_t dx_add(intptr_t lhs, intptr_t rhs);

/* The same external as bytecode calls it. */
CAMLprim value dx_add_boxed(value lhs, value rhs);

#endif
