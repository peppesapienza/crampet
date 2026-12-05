import CrampetDevice
import CrampetPrimitives
import Foundation
let long = String(repeating: "👍🏽", count: 118) + "🇮🇹é"
let a = ElementNode(ref: ElementRef(2), role: .staticText, nativeType: "StaticText", label: long, text: long, frame: Rect(x: 0, y: 0, width: 10, height: 10))
let b = ElementNode(ref: ElementRef(3), role: .button, nativeType: "Button", identifier: "dé.x/y:z", label: "a\u{85}b\u{7}c\rd", frame: Rect(x: 0, y: 0, width: 10, height: 10))
let c = ElementNode(ref: ElementRef(4), role: .button, nativeType: "Button", identifier: String(repeating: "a", count: 121), label: String(repeating: "x", count: 120), frame: Rect(x: 0, y: 0, width: 10, height: 10))
let root = ElementNode(ref: ElementRef(1), role: .application, nativeType: "Application", frame: Rect(x: 0, y: 0, width: 400, height: 800), children: [a, b, c])
let s = Snapshot(generation: 3, appID: "dev.example", root: root, system: [], screen: Size(width: 400, height: 800), takenAt: Date())
print(s.agentView().description)
