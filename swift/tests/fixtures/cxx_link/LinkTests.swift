import Parts
import Testing

@Test func cxxStandardLibraryLinks() {
  #expect(sorted_first(7, 3) == 3)
  #expect(variant_is_rejected() == 1)
}

@Test func zlibLinks() {
  #expect(zlib_checksum() == 0xCBF4_3926)
}
