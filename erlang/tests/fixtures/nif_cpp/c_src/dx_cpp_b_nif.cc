#include <erl_nif.h>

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

ERL_NIF_TERM probe(ErlNifEnv *env, int argc, const ERL_NIF_TERM argv[]) {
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
    throw std::runtime_error("dx_cpp_b");
  } catch (const std::runtime_error &e) {
    caught = std::string(e.what()) == "dx_cpp_b" ? 1 : 0;
  }
  return enif_make_tuple3(env, enif_make_int(env, caught),
                          enif_make_int(env, static_cast<int>(words.size())),
                          enif_make_int(env, next_call()));
}

// NOLINTNEXTLINE(cppcoreguidelines-avoid-non-const-global-variables)
ErlNifFunc funcs[] = {{"probe", 0, probe, 0}};

} // namespace

ERL_NIF_INIT(dx_cpp_b, funcs, nullptr, nullptr, nullptr, nullptr)
