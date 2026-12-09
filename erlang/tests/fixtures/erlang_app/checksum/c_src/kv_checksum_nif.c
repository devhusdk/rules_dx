#include <erl_nif.h>

#include "erlang/tests/fixtures/erlang_app/checksum/c_src/fnv1a.h"

static ERL_NIF_TERM fnv1a(ErlNifEnv *env, int argc, const ERL_NIF_TERM argv[]) {
  ErlNifBinary data;
  if (argc != 1 || !enif_inspect_binary(env, argv[0], &data)) {
    return enif_make_badarg(env);
  }
  return enif_make_uint(env, fnv1a_32(data.data, data.size));
}

ERL_NIF_INIT_PROLOGUE
ERL_NIF_INIT_GLOB
ERL_NIF_INIT_DECL(kv_checksum);
ERL_NIF_INIT_DECL(kv_checksum) {
  static ErlNifFunc funcs[] = {{"fnv1a", 1, fnv1a, 0}};
  static ErlNifEntry entry = {
      ERL_NIF_MAJOR_VERSION,
      ERL_NIF_MINOR_VERSION,
      "kv_checksum",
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
