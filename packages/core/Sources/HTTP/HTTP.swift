// Loopback HTTP/1.1 (module CrampetHTTP), shared infrastructure (docs/adr/0011).
// `HTTPServer` on SwiftNIO serves one async handler: the driver API inside CrampetDriver
// (Driver/Server) and the MCP endpoint in AgentTools. Linux-buildable. The only module that
// imports NIO.
