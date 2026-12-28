int next_line(int value) {
  if (value) {
    return 1;
    // NOLINTNEXTLINE(readability-else-after-return): the plugin needs it
  } else {
    return 2;
  }
}

int same_line(int value) {
  if (value) {
    return 1;
  } else { // NOLINT(readability-else-after-return): the plugin needs it
    return 2;
  }
}

// NOLINTBEGIN(readability-else-after-return): the plugin needs it
int range(int value) {
  if (value) {
    return 1;
  } else {
    return 2;
  }
}
// NOLINTEND(readability-else-after-return)
