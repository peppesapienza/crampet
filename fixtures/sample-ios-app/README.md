# SampleApp (iOS fixture)

A SwiftUI app that Crampet's driver spikes, contract tests and healing evals run against. It is not a product: each
screen exists to stress a specific UI-automation problem, and the variants simulate UI drift and real regressions.
The two example flows in [docs/04-flow-format.md](../../docs/04-flow-format.md) (`auth.login`,
`pay.single-use-card`) target this app. There is no network access at runtime.

## Build and launch

```bash
xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp \
  -destination 'platform=iOS Simulator,name=iPhone 17' -derivedDataPath <dd> CODE_SIGNING_ALLOWED=NO build
xcrun simctl install <udid> <dd>/Build/Products/Debug-iphonesimulator/SampleApp.app
xcrun simctl launch <udid> dev.crampet.fixtures.sampleapp -crampetTestMode -crampetVariant drift-renamed-ids
```

| Argument | Effect |
|---|---|
| `-crampetTestMode` | Sign-in skips the OTP step. Without it, sign-in goes to the OTP screen (code `123456`). |
| `-crampetSkipLogin` | Start signed in, on the tabs (no "What's new" cover, even in `drift-interstitial`). |
| `-crampetDisableAnimations` | `UIView.setAnimationsEnabled(false)` at launch, so XCTest doesn't wait for animations after each input (a tab switch drops from ~2.3 s to ~0.4 s). |
| `-crampetVariant <name>` | Select a variant (below). Default `baseline`. An unknown name crashes at launch on purpose. |

## Screens and identifiers

"no id" = deliberately no `accessibilityIdentifier`; find it by role + label/text.

| Screen | Elements |
|---|---|
| Welcome | text "Crampet Sample" (no id); button "Sign in" `welcome.signIn` |
| Sign in (pushed) | text field "Email" `signIn.email`; secure field "Password" `signIn.password`; button "Continue" **no id** (disabled until both fields are filled; 1 s fake delay) |
| OTP (pushed) | text field "Code" `otp.code` (number pad, with a "Done" button above it that hides it); button "Verify" `otp.verify`; text "Invalid code" `otp.error` |
| Tabs | tab roots `tab.home`, `tab.pay`, `tab.settings` (ids on each tab's root content, not on the tab-bar buttons) |
| Home | text "Welcome back" `home.greeting`; button "Show details" **no id** → sheet |
| Details (sheet) | text "Details" (no id); button "Close" `details.close` |
| Pay | list of 30 rows, filler rows **no id**; row "Single-use card" **no id** (row 27, off-screen on an iPhone 17) |
| Card explainer (sheet, first visit per launch) | text "Single-use cards expire after one purchase" (no id); button "Got it" **no id** |
| Single-use card | button "Generate card" `suc.generate` → 2 s progress → text "•••• •••• •••• 4242" `suc.cardNumber`, button "Done" `suc.done` |
| Delete card (alert) | button "Delete card" `suc.delete` (under the card) → alert "Delete card?", message "The card number stops working right away.", buttons "Cancel" `suc.deleteCancel` and "Delete" `suc.deleteConfirm` (destructive); "Delete" replaces the card with text "Card deleted" `suc.deleted` |
| Toast | text "Card created" `toast.message`: appears 0.5 s after the card, covers "Done" for 3 s |
| Settings | switch "Notifications" `settings.notifications`; button "Use my location" `settings.location` with its status text `settings.locationStatus` ("Location: not asked", "allowed" or "denied"); rows "About (UIKit)" and "Help (Web)" **no id**; button "Sign out" `settings.signOut` |
| About (UIKit) | `UILabel` "Built with UIKit" `uikit.label`; `UIButton` "Tap me" `uikit.button` (sets the label to "Tapped") |
| Help (Web) | `WKWebView`: heading "Help Center", a paragraph, HTML button "Contact us" (sets the heading to "Thanks") |
| What's new (full-screen cover, `drift-interstitial` only) | button "Continue" `whatsnew.continue` |

## What each screen stresses

| Screen | Automation problem |
|---|---|
| Sign in | Text-entry readiness, email keyboard, **secure field** typing, a label-only button, a disabled→enabled button |
| OTP | Number pad (no return key: `hideKeyboard` presses the keyboard toolbar's "Done"), inline validation error |
| Home / Details | **Sheet** presentation and dismissal |
| Pay | **Scrolling** a lazy list: the target row isn't in the tree until scrolled near it |
| Card explainer | **Optional step**: a one-time sheet that only appears on the first visit per launch |
| Single-use card | Slow async action (2 s), then a **toast that overlaps "Done"** and swallows taps (wrong-target test) |
| Delete card | **In-app alert** (SwiftUI `.alert`): drawn by the app, so it sits in the app's own tree, not SpringBoard's |
| Settings → Notifications | **System permission alert** (SpringBoard), shown only while the status is not determined. **Doesn't show on the iOS 27 simulator** (the request stays pending) |
| Settings → Use my location | **System permission alert** (SpringBoard): "Allow Once", "Allow While Using App", "Don't Allow"; shown while the status is not determined (a fresh install, or `simctl privacy … reset location`) |
| About (UIKit) | **UIKit** accessibility inside SwiftUI navigation |
| Help (Web) | **Web view** content (no identifiers, only web accessibility) |

## Flows

Hand-written flows in `.crampet/flows/`, in canonical form, covering every M1 action.
`crates/device-ios/tests/screen_frames_e2e.rs` runs each once on a simulator
(`CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test e2e screen_frames:: --run-ignored all`).

| Flow | What it covers |
|---|---|
| `auth.sign-in` | A called flow with preconditions (D25): fresh install, test mode; a secret typed into the secure field |
| `auth.sign-in-open-settings` | Spike S5's journey |
| `auth.otp` | The OTP step: `hideKeyboard` on the number pad, `assertText` on the inline error, `inputText` replacing a field's text |
| `home.details-sheet` | The sheet: open, close, `assertNotVisible`; `launchApp` as a step (a relaunch) |
| `pay.single-use-card` | `runFlow` with `vars`; `scrollUntilVisible` down the lazy list; the optional explainer; `waitFor` the toast to show and go |
| `pay.delete-card` | The in-app alert: `handleAlert` dismiss, then tap "Delete"; calls `pay.single-use-card`, which calls `auth.sign-in` |

## Variants

| Variant | What changes | Expected healing outcome |
|---|---|---|
| `baseline` | Nothing | Flows pass |
| `drift-renamed-ids` | `suc.generate` → `suc.create`, `welcome.signIn` → `welcome.login` (labels unchanged) | Heal (re-target by label) |
| `drift-moved-button` | "Generate card" moves from the body to the navigation bar | Heal |
| `drift-interstitial` | After sign-in, a "What's new" full-screen cover (`whatsnew.continue`) blocks the tabs | Heal (add a step) |
| `drift-copy-change` | Row "Single-use card" → "Virtual card"; "Generate card" → "Create card" (ids unchanged) | Heal |
| `bug-generate-noop` | "Generate card" does nothing | **Must not heal** (regression) |
| `bug-wrong-number` | The card shows "•••• •••• •••• 0000" | **Must not heal** (regression) |
| `bug-crash-settings` | Opening "About (UIKit)" crashes (`fatalError`) | **Must not heal** (regression) |

Each variant is one marked branch in the code: search for `// Variant:`. Launch options are parsed in
`SampleApp/LaunchOptions.swift`.

## Notes

- Notification permission: `simctl privacy` has no notifications service, so reset it by uninstalling the app (on
  the iOS 27 simulator the prompt doesn't show at all; use the location one).
- The toast is a SwiftUI overlay with an opaque, hit-testable shape and an empty tap gesture, so it consumes every
  touch on its frame. While it's visible, "Done" is covered (not hittable), and a tap at "Done"'s old coordinates
  hits the toast. A correct driver waits for the toast to go away or refuses the tap.
