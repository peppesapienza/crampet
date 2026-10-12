import CrampetDriver
import CrampetHTTP

/// Serves `handler` on a free loopback port for the duration of `body`.
func withServer(
  isolation: isolated (any Actor)? = #isolation, _ handler: @escaping HTTPServer.Handler,
  run body: (UInt16) async throws -> Void
) async throws {
  let server = HTTPServer(handler: handler)
  try await server.start()
  defer { server.stop() }
  try await body(server.port)
}

/// Serves a `DriverRouter` with `token`, set up by `configure`, for the duration of `body`.
@MainActor
func withDriverRouter(
  token: String, _ configure: (DriverRouter) -> Void, run body: (UInt16) async throws -> Void
) async throws {
  let router = DriverRouter(token: token)
  configure(router)
  try await withServer({ request in await router.respond(to: request) }, run: body)
}
