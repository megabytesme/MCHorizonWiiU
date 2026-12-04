# Builder 0.6.4 development candidate

Managed hosted Nightly builds can prune completed ext4 workspaces by age and
allocated file bytes. Automatic retention runs after verified publication
only for new managed roots provisioned with both limits. Roots provisioned
without a policy can use the standalone `retain` command with both limits.
`retain` previews the plan by default and applies it with `--apply`.

Retention checks the build's completion records and reopens the published
package before any removal. It keeps failed and interrupted jobs, unknown
entries, external caches and jobs whose published package is missing or
changed. It quarantines eligible jobs under the same locked root and writes
durable plan, intent and result records. Receipts report estimated file
blocks unlinked and the observed Linux filesystem free-space change. This
candidate installs no timer and performs no TRIM or Windows VHD reclamation.

The [managed builder guide](../builder.md#retain-completed-managed-workspaces)
describes enrollment and the standalone command. The
[development source inventory](../../catalog/builder-source-v0.6.4.json)
records Git-canonical hashes for the candidate's builder sources. The hosted
0.6.0 recipe contract still applies. The unsigned development catalog pins
0.6.4; catalog-driven builds still require the selected historical client
inventory to match.

Ubuntu WSL fixture tests cover real systemd service closure, NTFS package
verification, applied retention and rejection of bind-mounted aliases. Native
Cafe builds, Cemu and hardware qualification through the managed entry point
remain pending.
