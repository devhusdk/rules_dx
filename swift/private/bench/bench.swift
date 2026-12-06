import Foundation

/// Times `body` and writes the result to `$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json`.
public func dxBench(_ name: String, iterations: Int = 1_000, _ body: () -> Void) {
  var samples: [Double] = []
  for _ in 0..<10 {
    let start: UInt64 = DispatchTime.now().uptimeNanoseconds
    for _ in 0..<iterations { body() }
    samples.append(Double(DispatchTime.now().uptimeNanoseconds - start) / Double(iterations))
  }
  let mean: Double = samples.reduce(0, +) / Double(samples.count)
  let variance: Double = samples.map { ($0 - mean) * ($0 - mean) }.reduce(0, +) / Double(samples.count)
  let json: String =
    "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"\(name)\",\"unit\":\"ns/iter\","
    + "\"mean\":\(mean),\"stddev\":\(variance.squareRoot()),\"iterations\":\(iterations * samples.count)}]}\n"
  let dir: String = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] ?? "."
  do {
    try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
    try json.write(toFile: dir + "/dx-bench.json", atomically: true, encoding: .utf8)
  } catch {
    FileHandle.standardError.write(Data("dx-bench: \(error)\n".utf8))
    exit(1)
  }
  print("\(name): \(mean) ns/iter")
}
