# 0009 — MIT licence, open-core model
Status: Accepted · Date: 2026-09-26

## Context
The owner wants Crampet open source with a possible commercial side later.

## Decision
- The core repo is MIT-licensed.
- Commercial offerings, if any (shared run history, team review dashboards, hosted runners, SSO), are separate add-ons
  that plug into existing ports (repositories such as `RunRepository`, `AgentBackend`, `SecretProvider`, CI integrations). The core is never
  crippled to create them.
- Code borrowed from MIT/Apache projects keeps its notices (`THIRD_PARTY_NOTICES.md`).
- No telemetry by default.

## Alternatives considered
Apache-2.0 (patent grant), AGPL (copyleft, deters SaaS reuse but scares adopters), BSL (not OSI open source).

## Consequences
+ Maximum adoption and contribution friendliness.
− Competitors may reuse the code commercially; the moat is product quality, hosted services and speed.
