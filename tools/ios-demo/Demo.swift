import XCTest

// Run on a fresh, disposable simulator with the Release demo already installed.
final class Demo: XCTestCase {
  @MainActor
  func testLibrary() throws {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "dev.evidencekit.playground")
    func button(_ label: String) -> XCUIElement {
      app.buttons.matching(NSPredicate(format: "label CONTAINS %@", label)).firstMatch
    }
    func tap(_ element: XCUIElement) {
      XCTAssertTrue(element.waitForExistence(timeout: 6))
      element.tap()
    }
    func verify(_ label: String) {
      XCTAssertTrue(button(label).waitForExistence(timeout: 6), label)
    }
    app.launch()
    verify("30 days")
    sleep(3)
    tap(app.staticTexts["INV-418"].firstMatch)
    sleep(2)
    tap(button("30 days"))
    sleep(2)
    tap(button("Apply 14-day terms"))
    sleep(2)
    tap(button("Save revision"))
    verify("14 days")
    sleep(3)
    XCUIDevice.shared.press(.home)
    app.activate()
    verify("14 days")
    sleep(2)
    tap(button("Switch workspace"))
    verify("90 days")
    sleep(3)
    tap(button("Switch workspace"))
    verify("14 days")
    sleep(2)
    tap(button("14 days"))
    sleep(2)
    tap(button("Delete source"))
    sleep(2)
    tap(app.alerts.buttons["Delete"])
    XCTAssertTrue(app.staticTexts["No current source. Try an exact word or code."].waitForExistence(timeout: 5))
    sleep(3)
    app.terminate()
    app.launch()
    verify("Restore original sample")
    XCTAssertFalse(button("14 days").exists)
    sleep(2)
    tap(button("Restore original sample"))
    verify("30 days")
    sleep(3)
  }
}
