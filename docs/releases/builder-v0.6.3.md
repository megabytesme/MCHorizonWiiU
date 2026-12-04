# Builder 0.6.3 development candidate

The managed hosted Nightly builder runs each build in a fresh ext4 workspace.
It holds the root lock through completion and verifies that the exact systemd
invocation has stopped and its cgroup has closed before publishing the RPX,
WUHB, build record and Aroma code-heap report. Failed and interrupted
workspaces remain available for inspection.

Under WSL the package destination is on a fixed Windows NTFS drive outside the
distribution image. The Windows publisher uses pinned directory handles,
rejects reparse points and preserves any existing destination. Windows and
WSL both reopen and verify the published files. The package and distribution
image may share a physical disk.

The [managed builder guide](../builder.md#build-hosted-nightly-in-a-managed-workspace)
describes the direct Nightly command. The unsigned development catalog pins
0.6.3; catalog-driven builds still require the selected historical client
inventory to match. The candidate retains the
hosted 0.6.0 recipe contract. The [development source inventory](../../catalog/builder-source-v0.6.3.json)
records Git-canonical source hashes.

Ubuntu WSL host tests used fixture packages to check systemd shutdown and
cancellation, independent Windows package verification, and destination and
junction races. Native Cafe build, Cemu and hardware qualification through
the managed entry point remain pending. Automated retention and pruning
remain planned work.
