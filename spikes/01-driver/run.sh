#!/usr/bin/env bash
# Spike S1: run the driver scenario on a simulator (all the work happens in driver-spike, on DeviceIOS).
#
#   spikes/01-driver/run.sh                          # iPhone 17, opens DeviceHub
#   spikes/01-driver/run.sh --step-delay-ms 1500     # slow down to watch it live
#   spikes/01-driver/run.sh --headless               # no device viewer (CI)
#   spikes/01-driver/run.sh --device-name "iPhone 17 Pro"
#
# Report: .build/spike-01/report.md · driver log: .build/spike-01/driver.log
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release driver-spike "$@"
