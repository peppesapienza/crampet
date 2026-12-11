import CrampetDriverCore
import Foundation

/// `value` as the driver puts it on the wire.
func wireJSON(_ value: some Encodable) throws -> String {
  String(decoding: try JSONEncoder.driver.encode(value), as: UTF8.self)
}

/// `T` decoded from `wire` as the driver reads it.
func decodeWire<T: Decodable>(_: T.Type, from wire: String) throws -> T {
  try JSONDecoder.driver.decode(T.self, from: Data(wire.utf8))
}
