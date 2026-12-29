import Foundation

@main
struct Program {
  static func main() {
    let directory = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
    print("public let isDirectory = \(directory.hasDirectoryPath)")
  }
}
