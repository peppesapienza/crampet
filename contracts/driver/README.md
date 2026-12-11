# The driver API's `/v1` contract

The exact bytes of the driver API on the wire, generated from the Swift types in
`drivers/ios/CrampetDriverCore/Sources/CrampetDriverCore/API` with the encoder both ends use (`JSONEncoder.driver`: sorted keys,
Foundation's escaping and number formatting). Each file is compact JSON with no trailing newline.
The protocol itself is in [docs/08-interfaces.md §1](../../docs/08-interfaces.md).

- `commands/<name>/request*.json`: a request body (`{"payload":…}`) for the command named as in
  `DriverCommand` (`act`, `screenFrame`, …). `health` is a `GET` and sends no body; the router
  takes an empty body or `{"payload":{}}`.
- `commands/<name>/response*.json`: the response envelope. `screenFrame` answers with a raw JPEG
  body, so its file is the response's `x-crampet-frame-*` headers as a JSON object.
  `snapshot/response.unknown-element-type.json` holds element types no build has a constant for:
  they must decode and re-encode unchanged.
- `errors/<CODE>.json`: a failure envelope for every `DriverError.Code`.
- `invalid/*.json`: requests the driver must refuse with `INVALID_ARGS` (no identity key,
  out-of-range values, unknown cases, no payload).

## Who reads it

Every reader decodes each file and re-encodes it to the same bytes, and fails to decode every
`invalid/` file:

- The iOS driver: `drivers/ios/CrampetDriverCore/Tests/CrampetDriverCoreTests/DriverContractTests.swift`.
  Until the cutover, the Swift host's copy in `packages/core/Tests/DriverTests` reads them too.
- Rust: `crates/driver-api/tests/contract.rs` (`crampet-driver-api`).
- The Android driver (M10) will read the same files.

A file that no reader lists fails the tests, so a new file is listed on every side.

## Regenerating

The files come from the values listed in `DriverContractTests.swift`. After changing a wire type
or a listed value:

```bash
CRAMPET_WRITE_CONTRACTS=1 swift test --package-path drivers/ios/CrampetDriverCore --filter DriverContractTests
swift test --package-path drivers/ios/CrampetDriverCore --filter DriverContractTests   # check what was written
cargo nextest run -p crampet-driver-api
```

The first run writes the files while other tests read them, so it can fail; the second run is the
check. `invalid/`'s files are literal text in the same test, since no encoder writes them. A changed file is a change to the
published language: the Rust crate (and the Android driver) must follow in the same change.
