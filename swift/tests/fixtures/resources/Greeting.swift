import Foundation

func resourceText(_ name: String, in directory: String? = nil) -> String? {
  guard
    let url = Bundle.module.url(forResource: name, withExtension: "txt", subdirectory: directory)
  else {
    return nil
  }
  return try? String(contentsOf: url, encoding: .utf8)
}
