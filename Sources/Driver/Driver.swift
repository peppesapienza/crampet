// Driver (module CrampetDriver): everything shared by the host and the on-device driver.
// - API/: the published language, `Codable` request/response types of the driver HTTP API (/v1),
//   also mirrored by a future Kotlin driver. See docs/08-interfaces.md §1.
// - Server/: the driver-side HTTP server and command router, linked by the XCUITest bundle.
// Foundation only (plus Network.framework where available) so the module stays Linux-buildable.
