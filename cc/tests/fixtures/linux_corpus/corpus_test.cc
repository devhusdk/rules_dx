// Linux corpus test; SQLite plus OpenSSL plus ring shapes.
#include <array>
#include <cassert>
#include <cstddef>
#include <string>

#include "cc/tests/fixtures/linux_corpus/openssl.h"
#include "cc/tests/fixtures/linux_corpus/ring.h"
#include "cc/tests/fixtures/linux_corpus/sqlite.h"

namespace {

constexpr std::size_t kHexDigits = 64;
constexpr int kOpensslVersion = 30000000;

using HexDigest = std::array<char, kHexDigits + 1>;

void CheckCorpus() {
  dx_sqlite_db handle = 0;
  assert(dx_sqlite_open(":memory:", &handle) == 0);
  assert(dx_sqlite_exec(handle, "CREATE TABLE t(x)") == 0);
  assert(dx_sqlite_close(handle) == 0);
  assert(dx_sqlite_open(nullptr, &handle) != 0);

  assert(dx_openssl_version() == kOpensslVersion);
  HexDigest digest{};
  assert(dx_openssl_digest("abc", digest.data()) == 0);
  assert(std::string(digest.data()).size() == kHexDigits);
  assert(dx_openssl_digest(nullptr, digest.data()) != 0);

  HexDigest ring_out{};
  assert(dx_ring_hash("abc", ring_out.data()) == 0);
  assert(std::string(ring_out.data()).size() == kHexDigits);
  assert(std::string(digest.data()) != std::string(ring_out.data()));
  assert(dx_ring_asm_add(2, 3) == 5);
}

} // namespace

int main() {
  try {
    CheckCorpus();
  } catch (...) {
    return 1;
  }
  return 0;
}
