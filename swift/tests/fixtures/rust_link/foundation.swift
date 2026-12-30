import Foundation

/// Returns the length of a UUID string, or -1 when /bin/true cannot start.
@_cdecl("swift_uuid_length_after_true")
public func uuidLengthAfterTrue() -> Int32 {
  let process = Process()
  process.executableURL = URL(fileURLWithPath: "/bin/true")
  process.currentDirectoryURL = URL(fileURLWithPath: "/")
  do {
    try process.run()
  } catch {
    return -1
  }
  process.waitUntilExit()
  return Int32(UUID().uuidString.count) + process.terminationStatus
}
