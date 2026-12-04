// Linux corpus test; SQLite plus OpenSSL plus ring shapes.
#include <array>
#include <cstdlib>
#include <cstddef>
#include <string>

#include "cc/tests/fixtures/linux_corpus/openssl.h"
#include "cc/tests/fixtures/linux_corpus/ring.h"
#include "cc/tests/fixtures/linux_corpus/sqlite.h"

#define DX_CHECK(condition) \
  do {                      \
    if (!(condition)) abort(); \
  } while (0)

namespace {

constexpr std::size_t kHexDigits = 64;
constexpr int kOpensslVersion = 30000000;

using HexDigest = std::array<char, kHexDigits + 1>;

void CheckCorpus() {
  dx_sqlite_db handle = 0;
  DX_CHECK(dx_sqlite_open(":memory:", &handle) == 0);
  DX_CHECK(dx_sqlite_exec(handle, "CREATE TABLE t(x)") == 0);
  DX_CHECK(dx_sqlite_close(handle) == 0);
  DX_CHECK(dx_sqlite_open(nullptr, &handle) != 0);

  DX_CHECK(dx_openssl_version() == kOpensslVersion);
  HexDigest digest{};
  DX_CHECK(dx_openssl_digest("abc", digest.data()) == 0);
  DX_CHECK(std::string(digest.data()).size() == kHexDigits);
  DX_CHECK(dx_openssl_digest(nullptr, digest.data()) != 0);

  HexDigest ring_out{};
  DX_CHECK(dx_ring_hash("abc", ring_out.data()) == 0);
  DX_CHECK(std::string(ring_out.data()).size() == kHexDigits);
  DX_CHECK(std::string(digest.data()) != std::string(ring_out.data()));
  DX_CHECK(dx_ring_asm_add(2, 3) == 5);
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
