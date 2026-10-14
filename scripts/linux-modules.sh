# Sourced by the Linux CI scripts: the folders under Sources/ that must build on Linux (AGENTS.md,
# hard boundary 10). Driver pulls in HTTP (SwiftNIO), which is infrastructure and also portable.
linux_modules=(Primitives HTTP Driver Flows Execution Authoring Healing Projects Device)
