import Synchronization
import Testing

@Test func usesAnApiNewerThanTheDefaultMinimum() {
  let total = Mutex(1)
  total.withLock { $0 += 1 }
  let value = total.withLock { $0 }
  #expect(value == 2)
}
