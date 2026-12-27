import DxBench
import Twice

@main
struct Bench {
  static func main() {
    var total = 0
    dxBench("twice", iterations: 10) {
      total = twice(total &+ 1)
    }
  }
}
