static unsigned Twice(unsigned value) { return value * 2U; }

static int Classify(int value) {
  if (value == 0) {
    return 0;
  }
  return 1;
}

int main(void) {
  const unsigned doubled = Twice(0U);
  return Classify((int)doubled);
}
