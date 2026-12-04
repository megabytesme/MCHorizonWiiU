# Storage maintenance design

The managed hosted Nightly builder provisions disposable roots for tracked
execution, artifact promotion and opt-in retention. These roots have a
separate lifecycle from the older scratch lease and inventory. Programme
section 7 still requires native build qualification, deployment and storage
measurements.

## Implemented build lifecycle

The [managed builder](../builder.md#build-hosted-nightly-in-a-managed-workspace)
creates a new private ext4 root and a fresh job directory for each run. A
stable root lock serializes managed builds and stays held through package
verification and completion. A killed caller releases its lock. A job
without a valid completed record therefore remains retained even when the
lock becomes available. Provisioning fails for existing directories.

The transient systemd service records its exact invocation, boot and cgroup
identity before starting the fixed-path hosted Nightly builder. The caller
requires a matching successful status, normal systemd transport completion and
a fresh manager/cgroup closure check on the same boot. An inactive collected
unit must also have an absent cgroup. Failed and uncertain jobs keep their
workspace and any available evidence. Completed records contain the artifact
location and four SHA-256 values, with the files verified again after
publication. WSL requires a fixed Windows NTFS destination outside the
distribution image. Windows Python copies, flushes and verifies the packages
through pinned NTFS directory handles and rejects reparse points. Publication
renames the open staging handle and preserves any competing destination.
The caller verifies the packages again from
WSL before issuing a completion record. The Windows package and the distro
image may still be on the same physical disk.

The Ubuntu WSL fixture exercises both successful shutdown and caller
cancellation with a detached child in the service cgroup. The Windows
fixture independently reopens and hashes published packages and attempts a
junction swap while the staging directory is open.
The retention fixture also verifies that a changed NTFS package retains its
workspace and that restoring the exact package allows retention to proceed.
Native Cafe build qualification through this entry point is pending.

## Scope and trust

Only a new, explicitly provisioned class of project-owned, disposable build
jobs is eligible. Never infer disposability from a name, age, file size, or
an available lease. Existing scratch trees are report-only until individually
reviewed; do not automatically adopt them. Do not place source changes,
unique experiments, failure evidence needed for reproduction, physical
captures, user data, pinned toolchains, recovery archives, verified or
rollback packages in a disposable job. Outputs that must survive are promoted
and independently verified outside it before a successful completion can be
recorded. Unknown or incomplete classifications are retained.

The minimum practical model is cooperative: every producer and consumer of
an eligible job must use the lifecycle below, must not share paths or open
file descriptors with outside processes, and must not modify the job after
completion. The supervisor's cgroup covers descendants that remain in it; a
process can instead arrange work through an external service or process, and
an unrelated process with the same user identity can open the directory. An
unlocked flock, a dead parent, or an empty cgroup alone cannot prove there are
no such users. Cemu, other agents, interactive work, and arbitrary or
untrusted commands are not eligible merely because they used a lease.

For a stronger boundary, run eligible work under a separate restricted identity
and isolation arrangement that denies outside writers and access to user data,
prevents cgroup escape or delegation, and prevents passing file descriptors or
work to outside processes. This requires explicit platform design and testing;
a normal systemd user service and private mode bits do not isolate processes
running as the same user. Privileged processes and a malicious owner remain
outside that boundary. If those premises cannot be established, retain the job
and report why. Do not describe a cooperative contract as protection against
an adversarial same-user process.

## Managed retention

The [builder guide](../builder.md#retain-completed-managed-workspaces) shows
how to set a policy when provisioning a new root or supply one for a standalone
`retain` run. Automatic retention runs after successful publication only for
roots provisioned with both limits. A busy root leaves that maintenance run
deferred. The same root-wide flock protects
standalone plans and removals. `retain` without `--apply` only reports its plan.
The age clock starts at verified completion. After expiring old jobs, the
size limit orders eligible jobs from oldest to newest. The limit covers their
allocated file blocks with multiple links to one inode counted once. Failed,
interrupted and unknown jobs, audit metadata and external caches are outside
this budget. Keep reusable caches and any intentional holds outside the
managed roots. The builder's shared Cargo registry and installed toolchains
are outside its per-job workspace. Recent eligible jobs retain their local
build products until a limit selects them for removal.

An eligible job has consistent start, invocation, successful terminal and
completion records plus the same job and workspace identities. On the
original boot, retention also checks that the recorded systemd invocation
is closed. After reboot, the old invocation has ended and retention checks
the recorded ext4 inodes against the same provisioned root and its current
mount. It reopens and verifies the durable package before planning or
removing a job. The package path cannot cross a mounted subtree, which can
hide a managed workspace from an ancestry check. WSL also checks the Windows
directory identity and hashes through native NTFS handles. If the package was
moved, changed or has become inaccessible, the job stays available for review.
The root records its last
applied wall-clock observation. A rollback or a valid completion dated in
the future blocks the run.

The engine requires ext4 and Linux `openat2` on x86_64 or aarch64. It scans a
job completely, up to 250,000 entries and 64 nested directory levels, with
descriptor-relative operations that reject symlinks, special files, unsafe
permissions and mount crossings, including bind mounts on the same device.
A multiply linked file is eligible only when the scan finds every link in
the job. Removal rechecks inode identity and live link counts as links are
removed. The managed service sets a private file-creation mask. Older jobs
whose contents have unsafe permissions stay available for review.

Before removal, the engine writes a durable run plan and per-job intent,
atomically renames the job under a private `.quarantine-<job>` name on the
same mount and rechecks the entire inventory. It checks each entry during
removal. An error during removal stops that run. A later run preserves any
quarantine and never tries to finish a removal whose intent already exists.
For investigation, read the run plan, job intent and available results together.
A plan without a result means the run was interrupted. An intent without a
result leaves that job's outcome uncertain. The quarantine can contain a
partial tree. Keep the records available for review and verify the published
package independently before deciding on any recovery outside this workflow.

Run receipts report estimated logical or allocated file bytes unlinked, and
the separate observed Linux filesystem free-space delta. Concurrent activity
and metadata writes can affect that delta. Windows free space and VHD
allocation require independent measurements. The retention command performs
no TRIM, VHD compaction or distribution maintenance.

## Qualification

The Ubuntu WSL fixtures use disposable Linux and Windows temporary roots.
They cover lease contention, failed and interrupted jobs, age and allocated
size ordering, dry-run, internal and external hardlinks, symlinks, FIFOs,
bind mounts and separate mounts, changed inventories, clock rollback,
unavailable accounting, durable removal intent and post-build execution.

Qualification on full Cafe builds still needs peak-space and cache-reuse
measurements, and independent Windows free-space and VHD measurements from
disposable data. Deployment is a separate step. Offline VHD compaction would
require verified backups, appropriate locking, a stopped distribution and a
supported WSL mechanism.

## Ben-Desktop capability check — 4 December

WSL reports version 3.0.5.0. Its installed `wsl --help` lists the supported
`wsl --manage <Distro> --compact` operation separately from `--resize`, and
`--set-sparse` separately enables sparse-VHD reclamation. Ubuntu's root
reported ext4 with `discard` enabled. The existing `ext4.vhdx` was not
marked sparse; its observed file length was 53,191,114,752 bytes. A guest
`fstrim -nv /` dry run printed `0 B (dry run) trimmed`; this is not an
estimate of actual Windows space recoverable. No TRIM, sparse conversion,
compaction, scheduled task or VHD capacity change was performed.

The [WSL command source](https://github.com/microsoft/WSL/blob/master/localization/strings/en-US/Resources.resw)
describes compaction and sparse mode; Microsoft documents that the global
[`sparseVhd` setting](https://learn.microsoft.com/en-us/windows/wsl/wsl-config)
applies to newly created VHDs. The documented compaction qualification above
still applies to the existing distribution. Do not infer automatic reclamation
from guest free space or enable sparse mode as a substitute for verified
backups and independent VHD measurements.
