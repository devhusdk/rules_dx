import DxBench
import Foundation

var total = 0
dxBench("parse_small", iterations: 100) {
  total &+= "12345".utf8.reduce(0) { $0 &* 10 &+ Int($1 &- 48) }
}
dxBench("parse \"quoted\" \\ ,x", iterations: 10) {
  total &+= "7".utf8.count
}
var runs = 0
dxBench("count", iterations: 10) { runs += 1 }
precondition(runs == 1 || ProcessInfo.processInfo.environment["DX_BENCH"] == "1", "\(runs) runs")
if total == 0 { print("unreachable") }
