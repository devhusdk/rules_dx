import Flutter
import UIKit

@main
@objc internal class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  internal func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
  }
}
