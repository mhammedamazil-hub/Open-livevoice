import XCTest
import Metal
final class Walk: XCTestCase {
  let board = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  func shot(_ n: String) {
    try! XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "/tmp/ui-\(n).png"))
  }
  func answer(_ n: String) {
    let alert = board.alerts.firstMatch
    if alert.waitForExistence(timeout: 8) {
      shot(n)
      print("ALERT", alert.label, alert.buttons.allElementsBoundByIndex.map { $0.label })
      for b in ["Allow", "OK"] where alert.buttons[b].exists { alert.buttons[b].tap(); return }
    } else { print("NO ALERT", n) }
  }
  func testWalk() {
    continueAfterFailure = true
    print("METAL", MTLCreateSystemDefaultDevice()?.name ?? "none")
    let app = XCUIApplication(bundleIdentifier: "app.penlight")
    app.launch(); sleep(8); shot("start")
    let h = app.frame.height, w = app.frame.width
    print("FRAME", w, h)
    func tap(_ x: CGFloat, _ y: CGFloat) {
      app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y)).tap()
    }
    tap(100, h - 130); sleep(4); shot("field")
    let keys = app.keyboards.keys
    print("KEYBOARD", app.keyboards.count, "KEYS", keys.count)
    for k in ["q", "w", "e"] where keys[k].exists { keys[k].tap() }
    if app.keyboards.count > 0, keys["q"].exists == false { app.typeText("qwe") }
    sleep(1); shot("typed")
    let top = app.keyboards.count > 0 ? app.keyboards.firstMatch.frame.minY : h - 34
    print("KEYBOARD TOP", top)
    tap(w - 90, top - 96); sleep(1)
    answer("alert1"); answer("alert2"); sleep(3); shot("running")
    sleep(5); shot("later")
    XCUIDevice.shared.orientation = .landscapeLeft; sleep(4); shot("sideways")
    XCTAssertEqual(app.state, .runningForeground)
  }
}
