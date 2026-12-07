#include <erl_nif.h>

#include <array>
#include <cstddef>
#include <stdexcept>
#include <string>
#include <vector>

namespace {

constexpr int kWordCount = 64;
constexpr std::size_t kWordWidth = 40;

// Each NIF library owns its copy of the C++ runtime, so this counter is per
// library.
int next_call() {
  static int calls = 0;
  return ++calls;
}

ERL_NIF_TERM probe(ErlNifEnv *env, int argc, const ERL_NIF_TERM *argv) {
  // The VM calls probe/0 with argc 0 only, so there is no badarg branch to
  // cover.
  (void)argc;
  (void)argv;
  std::vector<std::string> words;
  words.reserve(kWordCount);
  for (int i = 0; i < kWordCount; ++i) {
    words.push_back(std::string(kWordWidth, 'a') + std::to_string(i));
  }
  int caught = 0;
  try {
    throw std::runtime_error("dx_cpp_a");
  } catch (const std::runtime_error &e) {
    caught = std::string(e.what()) == "dx_cpp_a" ? 1 : 0;
  }
  return enif_make_tuple3(env, enif_make_int(env, caught),
                          enif_make_int(env, static_cast<int>(words.size())),
                          enif_make_int(env, next_call()));
}

} // namespace

// ERL_NIF_INIT needs a C array for its table, so the entry is spelled out.
ERL_NIF_INIT_PROLOGUE
ERL_NIF_INIT_GLOB
ERL_NIF_INIT_DECL(dx_cpp_a) {
  static std::array<ErlNifFunc, 1> funcs = {{{"probe", 0, probe, 0}}};
  static ErlNifEntry entry = {
      ERL_NIF_MAJOR_VERSION,
      ERL_NIF_MINOR_VERSION,
      "dx_cpp_a",
      static_cast<int>(funcs.size()),
      funcs.data(),
      nullptr,
      nullptr,
      nullptr,
      nullptr,
      ERL_NIF_VM_VARIANT,
      1,
      sizeof(ErlNifResourceTypeInit),
      ERL_NIF_MIN_ERTS_VERSION,
  };
  ERL_NIF_INIT_BODY;
  return &entry;
}
ERL_NIF_INIT_EPILOGUE
