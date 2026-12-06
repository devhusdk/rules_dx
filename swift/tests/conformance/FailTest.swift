import Conformance
import Testing

@Test internal func failingCase() {
  #expect(greet("world") == "goodbye world")
}
