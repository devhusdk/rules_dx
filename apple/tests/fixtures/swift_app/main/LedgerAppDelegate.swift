import Foundation
import LedgerCore
import LedgerKit
import UIKit

@main
internal final class LedgerAppDelegate: UIResponder, UIApplicationDelegate {
  internal var window: UIWindow?

  internal func application(
    _: UIApplication,
    didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    let root: UIViewController = UIViewController()
    let label: UILabel = UILabel(frame: CGRect(x: 20, y: 80, width: 280, height: 40))
    root.view.addSubview(label)
    let keyWindow: UIWindow = UIWindow(frame: UIScreen.main.bounds)
    keyWindow.rootViewController = root
    keyWindow.makeKeyAndVisible()
    window = keyWindow

    guard let path = Bundle.main.path(forResource: "entries", ofType: "txt"),
      let text = try? String(contentsOfFile: path, encoding: .utf8),
      let ledger = Ledger(text: text)
    else {
      return true
    }
    let total: Int32 = ledger_total(text)
    label.text = "\(total) cents"
    guard total == ledger.total else {
      return true
    }
    let documents: URL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    let state: String = ledger.state(platform: String(cString: ledger_platform()), total: total)
    try? state.write(
      to: documents.appendingPathComponent("ledger-state.txt"), atomically: true, encoding: .utf8)
    return true
  }
}
