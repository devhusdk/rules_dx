#include <cassert>

#include "abi.h"

namespace {
constexpr int kApiVersion = 999;
} // namespace

int main() {
  assert(abi_api_version() == kApiVersion);
  assert(abi_api_version() != 1);
  const abi_store_t *bad = abi_create(1, 4);
  assert(bad == nullptr);
  abi_store_t *own = abi_create(kApiVersion, 1);
  assert(own != nullptr);
  assert(abi_len(own) == 0);
  abi_destroy(own);
  return 0;
}
