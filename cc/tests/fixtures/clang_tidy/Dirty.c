// Fixture whose clang-tidy log names its own file.
int pick(int flag);

int pick(int flag) {
  if (flag) {
    return 1;
  } else {
    return 2;
  }
}
