union Early {
  1: i32 number,
  2: string word,
}

struct Choices {
  1: list<Early> early_list,
  2: set<Early> early_set,
  3: map<i32, Early> early_values,
  4: map<Early, i32> early_keys,
  5: list<Late> late_list,
  6: set<Late> late_set,
  7: map<i32, Late> late_values,
  8: map<Late, i32> late_keys,
  9: map<Early, Late> pairs,
}

union Late {
  1: i32 number,
  2: string word,
}
