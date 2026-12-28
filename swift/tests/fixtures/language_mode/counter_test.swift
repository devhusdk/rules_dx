import LanguageMode
import Testing

@Test func countsInMutableGlobalState() {
  #expect(nextGreeting()?.lastPathComponent == "1")
}
