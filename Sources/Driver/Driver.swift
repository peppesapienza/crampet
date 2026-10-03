// Driver (module CrampetDriver): everything shared by the host and the on-device driver.
// - API/: the published language, `Codable` request/response types of the driver HTTP API (/v1),
//   also mirrored by a future Kotlin driver. See docs/08-interfaces.md §1.
// - Server/: the driver-side command router, served through CrampetHTTP and linked by the
//   XCUITest bundle.
// Foundation and CrampetHTTP only, so the module stays Linux-buildable.
