// What a macOS screen reader sees of a running app: walks the Accessibility tree of the process
// with the given pid and prints each element's role, label and value, indented, to `depth` (12)
// levels. The caller (Terminal, the IDE) needs Accessibility permission in System Settings ›
// Privacy & Security. `swift ax-dump.swift <pid> [depth]`; see docs/spikes/13-gpui-kit.md.
import ApplicationServices
import Foundation

func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
  var value: AnyObject?
  return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func dump(_ element: AXUIElement, _ level: Int, _ depth: Int, _ count: inout Int) {
  count += 1
  let role = attribute(element, kAXRoleAttribute) as? String ?? "?"
  let parts = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute]
    .compactMap { attribute(element, $0).map { "\($0)" } }
    .filter { !$0.isEmpty }
    .map { $0.count > 60 ? String($0.prefix(60)) + "…" : $0 }
  print(String(repeating: "  ", count: level) + role + " " + parts.joined(separator: " | "))
  guard level < depth, let children = attribute(element, kAXChildrenAttribute) as? [AXUIElement]
  else { return }
  for child in children { dump(child, level + 1, depth, &count) }
}

let args = CommandLine.arguments
guard args.count > 1, let pid = pid_t(args[1]) else {
  print("usage: swift ax-dump.swift <pid> [depth]")
  exit(2)
}
guard AXIsProcessTrusted() else {
  print("not trusted: give this terminal Accessibility permission")
  exit(1)
}
let app = AXUIElementCreateApplication(pid)
// AccessKit builds its tree when a client first asks; give it a moment, then ask again.
_ = attribute(app, kAXWindowsAttribute)
Thread.sleep(forTimeInterval: 1)
var count = 0
dump(app, 0, args.count > 2 ? Int(args[2]) ?? 12 : 12, &count)
print("\(count) elements")
