// Linux corpus test; SQLite plus OpenSSL plus ring shapes.
#include <array>
#include <cstddef>
#include <cstdlib>
#include <string>

#include "cc/tests/fixtures/linux_corpus/openssl.h"
#include "cc/tests/fixtures/linux_corpus/ring.h"
#include "cc/tests/fixtures/linux_corpus/sqlite.h"

namespace {
void Check(bool holds) {
  if (!holds) {
    std::abort();
  }
}
} // namespace

namespace {

constexpr std::size_t kHexDigits = 64;
constexpr int kOpensslVersion = 30000000;

using HexDigest = std::array<char, kHexDigits + 1>;

constexpr int kSum = 5;

void CheckCorpus() {
  dx_sqlite_db handle = 0;
  Check(dx_sqlite_open(":memory:", &handle) == 0);
  Check(dx_sqlite_exec(handle, "CREATE TABLE t(x)") == 0);
  Check(dx_sqlite_close(handle) == 0);
  Check(dx_sqlite_open(nullptr, &handle) != 0);

  Check(dx_openssl_version() == kOpensslVersion);
  HexDigest digest{};
  Check(dx_openssl_digest("abc", digest.data()) == 0);
  Check(std::string(digest.data()).size() == kHexDigits);
  Check(dx_openssl_digest(nullptr, digest.data()) != 0);

  HexDigest ring_out{};
  Check(dx_ring_hash("abc", ring_out.data()) == 0);
  Check(std::string(ring_out.data()).size() == kHexDigits);
  Check(std::string(digest.data()) != std::string(ring_out.data()));
  Check(dx_ring_asm_add(2, 3) == kSum);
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
