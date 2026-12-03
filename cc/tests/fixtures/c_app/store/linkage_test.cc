#include <array>
#include <cstddef>
#include <cstring>

#include "cc/tests/fixtures/c_app/store/store.h"

int main() {
  store_t store;
  constexpr std::size_t kErrLen = 64;
  std::array<char, kErrLen> err{};
  if (store_load("cc/tests/fixtures/c_app/store/stock.json", &store, err.data(),
                 err.size()) != 0) {
    return 1;
  }
  const bool loaded = store.count == 3 &&
                      store_find(&store, "nut-m6") != nullptr &&
                      store_find(&store, "nut-m6")->qty == 0;
  store_free(&store);
  return loaded ? 0 : 1;
}
