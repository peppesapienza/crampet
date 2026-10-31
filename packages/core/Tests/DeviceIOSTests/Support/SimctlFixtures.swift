/// Trimmed real output of Xcode 27.0's `xcrun simctl list … -j` (paths and sizes removed).
enum SimctlFixtures {
  static let bootedIPhone17 = "434520FE-6536-47E8-BAEF-84D1A8A00F6D"
  static let iPhone17OnIOS26 = "D67F0145-631B-4118-AFA0-5300AF417F51"

  static let devices = #"""
    {
      "devicetypes": [
        {
          "name": "iPhone 17",
          "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
          "productFamily": "iPhone"
        },
        {
          "name": "iPhone 17 Pro",
          "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro",
          "productFamily": "iPhone"
        }
      ],
      "devices": {
        "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [
          {
            "udid": "866227F1-511D-4B77-88E5-98BC6C7F6461",
            "lastUsedAt": "2026-08-21T23:43:00Z",
            "isAvailable": true,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro",
            "state": "Shutdown",
            "name": "iPhone 17 Pro"
          },
          {
            "udid": "434520FE-6536-47E8-BAEF-84D1A8A00F6D",
            "lastUsedAt": "2026-09-30T11:11:43Z",
            "isAvailable": true,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
            "state": "Booted",
            "name": "iPhone 17"
          }
        ],
        "com.apple.CoreSimulator.SimRuntime.iOS-26-5": [
          {
            "udid": "D67F0145-631B-4118-AFA0-5300AF417F51",
            "lastUsedAt": "2026-09-29T12:01:12Z",
            "isAvailable": true,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
            "state": "Shutdown",
            "name": "iPhone 17"
          }
        ],
        "com.apple.CoreSimulator.SimRuntime.watchOS-11-0": [
          {
            "availabilityError": "runtime profile not found using “System” match policy",
            "udid": "7A13CBD7-E8C2-4213-9CDB-C04CF587B3C7",
            "isAvailable": false,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.Apple-Watch-Series-10-46mm",
            "state": "Shutdown",
            "name": "Apple Watch Series 10 (46mm)"
          }
        ],
        "com.apple.CoreSimulator.SimRuntime.iOS-18-0": [
          {
            "availabilityError": "runtime profile not found using “System” match policy",
            "udid": "5478ACAC-F153-4E6F-B206-C5D46A505ADB",
            "isAvailable": false,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-16",
            "state": "Shutdown",
            "name": "iPhone 16"
          }
        ]
      }
    }
    """#

  /// `simctl list -j runtimes`: iOS 27.0 runs iPhone Air, 17 and 18, iOS 26.5 iPhone Air and 17; the
  /// watchOS one isn't iOS and the iOS 18.0 one isn't available.
  static let runtimes = #"""
    {
      "runtimes": [
        {
          "identifier": "com.apple.CoreSimulator.SimRuntime.iOS-26-5",
          "version": "26.5",
          "platform": "iOS",
          "isAvailable": true,
          "name": "iOS 26.5",
          "supportedDeviceTypes": [
            {
              "name": "iPhone Air",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-Air",
              "productFamily": "iPhone"
            },
            {
              "name": "iPhone 17",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
              "productFamily": "iPhone"
            }
          ]
        },
        {
          "identifier": "com.apple.CoreSimulator.SimRuntime.iOS-27-0",
          "version": "27.0",
          "platform": "iOS",
          "isAvailable": true,
          "name": "iOS 27.0",
          "supportedDeviceTypes": [
            {
              "name": "iPhone Air",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-Air",
              "productFamily": "iPhone"
            },
            {
              "name": "iPhone 17",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
              "productFamily": "iPhone"
            },
            {
              "name": "iPhone 18",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-18",
              "productFamily": "iPhone"
            }
          ]
        },
        {
          "identifier": "com.apple.CoreSimulator.SimRuntime.watchOS-11-0",
          "version": "11.0",
          "platform": "watchOS",
          "isAvailable": true,
          "name": "watchOS 11.0",
          "supportedDeviceTypes": []
        },
        {
          "identifier": "com.apple.CoreSimulator.SimRuntime.iOS-18-0",
          "version": "18.0",
          "platform": "iOS",
          "isAvailable": false,
          "name": "iOS 18.0",
          "supportedDeviceTypes": [
            {
              "name": "iPhone 16",
              "identifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-16",
              "productFamily": "iPhone"
            }
          ]
        }
      ]
    }
    """#
}
