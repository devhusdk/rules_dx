#include "erlang/tests/fixtures/negative/undeclared_header/hidden.h"
#include <erl_nif.h>

static ERL_NIF_TERM probe(ErlNifEnv *env, int argc, const ERL_NIF_TERM argv[]) {
  (void)argc;
  (void)argv;
  return enif_make_int(env, HIDDEN);
}

ERL_NIF_INIT_PROLOGUE
ERL_NIF_INIT_GLOB
ERL_NIF_INIT_DECL(probe);
ERL_NIF_INIT_DECL(probe) {
  static ErlNifFunc funcs[] = {{"probe", 0, probe, 0}};
  static ErlNifEntry entry = {
      ERL_NIF_MAJOR_VERSION,
      ERL_NIF_MINOR_VERSION,
      "probe",
      (int)(sizeof(funcs) / sizeof(funcs[0])),
      funcs,
      NULL,
      NULL,
      NULL,
      NULL,
      ERL_NIF_VM_VARIANT,
      1,
      sizeof(ErlNifResourceTypeInit),
      ERL_NIF_MIN_ERTS_VERSION,
  };
  ERL_NIF_INIT_BODY;
  return &entry;
}
ERL_NIF_INIT_EPILOGUE
