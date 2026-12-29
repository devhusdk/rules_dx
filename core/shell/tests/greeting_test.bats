#!/usr/bin/env bats

setup() {
  bats_load_library bats-support
  bats_load_library bats-assert
}

load lib/bats_greeting

@test "a helper that the file loads" {
  run greeting world
  assert_success
  assert_output "hello world"
}

@test "a file in data beside the test" {
  run cat "${BATS_TEST_DIRNAME:?}/greeting.txt"
  assert_output --partial "hello from data"
}
