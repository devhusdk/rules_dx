enum { kMaxArgc = 100, kOverLimitStatus = 2 };

int main(int argc, char **argv) {
  (void)argv;
  int count = argc;
  if (count > kMaxArgc) {
    return kOverLimitStatus;
  }
  return 0;
}
