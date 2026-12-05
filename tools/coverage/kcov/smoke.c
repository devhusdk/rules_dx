enum { kMaxArgc = 100, kOverLimitStatus = 2 };

int main(int argc, char **argv) {
  int x = argc;
  if (x > kMaxArgc) {
    return kOverLimitStatus;
  }
  return 0;
}
