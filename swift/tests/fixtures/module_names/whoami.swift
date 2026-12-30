@main
struct WhoAmI {
  static func main() { print(#fileID.split(separator: "/")[0]) }
}
