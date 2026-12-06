import Conformance
import Testing

@Test internal func passingCase() {
  #expect(greet("world") == "hello world")
}
