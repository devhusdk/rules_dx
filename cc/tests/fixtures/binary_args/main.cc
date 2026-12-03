#include <cstring>
#include <fstream>

int main(int argc, char *const *argv) {
  if (argc != 3 || std::strcmp(argv[1], "--marker") != 0) {
    return 1;
  }
  const std::ifstream marker(argv[2]);
  return marker.good() ? 0 : 2;
}
