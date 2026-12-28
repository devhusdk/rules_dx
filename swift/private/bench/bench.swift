import Foundation

private struct Row: Codable {
  let name: String
  let unit: String
  let mean: Double
  let stddev: Double
  let iterations: Int
}

private struct Document: Codable {
  var schema = "dx-bench/v1"
  var results: [Row] = []
}

/// Times body over iterations and records the result as dx-bench/v1 JSON.
public func dxBench(_ name: String, iterations: Int = 1000, _ body: () -> Void) {
  let environment = ProcessInfo.processInfo.environment
  let measuring = environment["DX_BENCH"] == "1"
  let iterations = measuring ? iterations : 1
  var samples: [Double] = []
  for _ in 0..<(measuring ? 10 : 1) {
    let start = DispatchTime.now().uptimeNanoseconds
    for _ in 0..<iterations { body() }
    samples.append(Double(DispatchTime.now().uptimeNanoseconds - start) / Double(iterations))
  }
  let mean = samples.reduce(0, +) / Double(samples.count)
  let variance = samples.map { ($0 - mean) * ($0 - mean) }.reduce(0, +) / Double(samples.count)
  let dir = environment["TEST_UNDECLARED_OUTPUTS_DIR"] ?? "."
  let url = URL(fileURLWithPath: dir).appendingPathComponent("dx-bench.json")
  do {
    try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
    var document = Document()
    if FileManager.default.fileExists(atPath: url.path) {
      document = try JSONDecoder().decode(Document.self, from: Data(contentsOf: url))
    }
    document.results.append(
      Row(
        name: name, unit: "ns/iter", mean: mean, stddev: variance.squareRoot(),
        iterations: iterations * samples.count))
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    var data = try encoder.encode(document)
    data.append(0x0a)
    try data.write(to: url, options: .atomic)
  } catch {
    FileHandle.standardError.write(Data("dx-bench: \(error)\n".utf8))
    exit(1)
  }
  print("\(name): \(mean) ns/iter")
}
