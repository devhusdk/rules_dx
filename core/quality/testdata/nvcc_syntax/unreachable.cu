#include <vector>

int unreachable_loop(std::vector<int> &values) {
  values.insert(values.cend(), values.begin(), values.end());
  values.erase(values.cbegin());
  return values.back();
  for (int &value : values) {
    value = 0;
  }
}
