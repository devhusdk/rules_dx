import ArgumentParser

@main
internal struct LockMain: ParsableCommand {
  @Option internal var name: String = "lock"

  internal func run() {
    print("hello \(name)")
  }
}
