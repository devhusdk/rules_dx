#include <array>
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <string>

#include "abi.h"

namespace {

constexpr std::size_t kDigestLength = 64;

std::string ReadFile(const char *path) {
  std::array<char, kDigestLength + 1> buffer{};
  FILE *file = std::fopen(path, "r");
  assert(file != nullptr);
  const std::size_t count = std::fread(buffer.data(), 1, kDigestLength, file);
  assert(count == kDigestLength);
  const int closed = std::fclose(file);
  assert(closed == 0);
  buffer[kDigestLength] = '\0';
  return {buffer.data()};
}

int Run() {
  assert(abi_api_version() == 1);
  const std::string build_id = abi_build_id();
  assert(!build_id.empty());
  assert(build_id.find('|') != std::string::npos);
  assert(abi_arch_bits() == static_cast<int32_t>(sizeof(void *) * 8));
  abi_store_t *store = abi_create(1, 2);
  assert(store != nullptr);
  assert(abi_len(store) == 0);
  assert(abi_push(store, 7) == ABI_ERROR_OK);
  assert(abi_push(store, 8) == ABI_ERROR_OK);
  assert(abi_push(store, 9) == ABI_ERROR_FULL);
  int32_t out = 0;
  assert(abi_pop(store, &out) == ABI_ERROR_OK && out == 8);
  assert(abi_pop(store, &out) == ABI_ERROR_OK && out == 7);
  assert(abi_pop(store, &out) == ABI_ERROR_EMPTY);
  assert(abi_pop(nullptr, &out) == ABI_ERROR_ARG);
  assert(abi_len(nullptr) == -1);
  abi_destroy(store);
  const char *srcdir = std::getenv("TEST_SRCDIR");
  const char *digest_rloc = std::getenv("ABI_DIGEST");
  assert(srcdir != nullptr && digest_rloc != nullptr);
  const std::string digest_path = std::string(srcdir) + "/" + digest_rloc;
  const std::string digest = ReadFile(digest_path.c_str());
  for (const char digit : digest) {
    assert(('0' <= digit && digit <= '9') || ('a' <= digit && digit <= 'f'));
  }
  return 0;
}

} // namespace

int main() {
  try {
    return Run();
  } catch (const std::exception &error) {
    (void)std::fprintf(stderr, "%s\n", error.what());
    return 1;
  }
}
