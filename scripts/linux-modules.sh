# Sourced by check.sh and the Linux scripts: the folders under packages/core/Sources/ that must build on Linux
# (AGENTS.md, hard boundary 10). Driver pulls in HTTP (SwiftNIO), which is infrastructure and also portable.
# Secrets is an adapter, but reads only the environment and a file, so it builds on Linux too.
linux_modules=(Primitives YAML HTTP Driver Flows Execution Authoring Healing Projects Device Secrets)
