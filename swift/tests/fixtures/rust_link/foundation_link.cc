extern "C" int swift_uuid_length_after_true();

int main() {
  constexpr int kUuidStringLength = 36;
  return swift_uuid_length_after_true() == kUuidStringLength ? 0 : 1;
}
