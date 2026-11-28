#include <array>
#include <cstring>

#include "cc/tests/fixtures/c_app/store/store.h"

int main() {
  store_t store;
  std::array<char, 64> err{};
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
