# Storage maintenance design

The managed hosted Nightly builder implements workspace creation, tracked
execution and artifact promotion. The disposable roots it provisions are
separate from the scratch lease and inventory. The retention and removal
workflow below remains proposed. Programme section 7 remains incomplete.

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

## Proposed lifecycle

1. Explicitly provision a private root outside repositories, with a versioned
   identity and a stable lock stored outside individual jobs. Reject existing
   directories and ambiguous paths; never convert an arbitrary tree into a
   cleanup root. Validate ownership, permissions, mount identity and markers at
   every operation. Restrict supported filesystems and mount arrangements to
   those whose locking and descriptor-relative operations have been verified.
2. Under the root lock, allocate an unpredictable job identity and exclusive
   directory and persist its initial metadata. Record the disposable class,
   policy version, root and directory identity, and supervisor invocation.
3. Execute the build in a uniquely identified transient systemd service with
   control-group cleanup and no delegation. Keep ownership of the job through
   service shutdown, including cancellation and storage-check failures. Verify
   the exact invocation, unit termination and cgroup emptiness; failures or
   uncertain systemd state leave the job retained. Do not kill units by a
   guessed name. Reboot, transport failure, abandoned jobs or lost lifecycle
   records default to retained, not completed.
4. Record completion only after all required outputs and evidence have been
   promoted and verified, and the isolation or cooperative-use preconditions
   are satisfied. Persist state transitions and parent directories so a crash
   cannot turn an incomplete job into a deletion candidate. Failures whose
   evidence has not been reviewed remain retained. Never use lease availability
   alone to upgrade state.
5. A maintenance run takes the same root-wide lock as job creation and state
   transitions. It checks policy and elapsed age conservatively, identifies
   completed eligible jobs, and skips active, uncertain, held or pinned jobs.
   Age and size limits are configurable; bad configuration, clock rollback,
   incomplete scans or an inability to verify identity must fail closed.
   Shared caches require their own identity, concurrency and retention design;
   do not run indiscriminate `cargo clean` or assume that scratch jobs are
   interchangeable caches.
6. Before removal, validate the job by directory descriptor and atomically move
   it to a private quarantine on the same mount while holding the lock. Check
   identity again. Descriptor-relative traversal must refuse symlinks, mount
   crossings including same-device bind mounts, hardlinks, special files,
   changed entries and unsupported filesystem features. Use kernel-enforced
   path resolution and mount identity where available, and fail closed when
   they cannot be established. The root lock alone does not stop outside
   writers; the trust or isolation premise above is essential. Retain on any
   ambiguity. Define and test interruption recovery before enabling deletion.
7. Write a durable receipt for each decision and each outcome, including
   policy, job identity, timestamps, eligibility evidence, skips, errors and
   partial completion. Record logical/allocated file-entry totals only as
   estimates, separately from an observed guest free-space change. Concurrent
   filesystem activity makes a free-space delta approximate. VHD physical
   allocation and Windows free-space changes are separate measurements; a
   guest deletion does not prove physical space was reclaimed.

Dry-run must use the same eligibility and validation rules without renaming or
removing anything. Audit reports exclusions and uncertainty. An event-driven
post-build run or a supported idle schedule can invoke the same locked engine,
only after the safety properties are implemented and tested. Installation and
activation are separate operational steps. No automatic cleanup, timer, TRIM,
VHD compaction or distribution modification is authorized by this design.
Offline compaction additionally requires verified backups, appropriate locking,
no active jobs, a stopped distribution and a supported WSL mechanism.

## Verification before activation

Tests must use fresh disposable fixture roots and independent sentinel files.
Exercise real systemd integration where available, and skip with a clear
reason when unavailable; unit tests alone do not establish cgroup behavior.

- Verify creation, promotion, successful completion, retention by age and size,
  deterministic dry-run, receipts, and recovery from interruption at every
  state transition, quarantine and deletion stage. No incomplete state may
  become eligible after restart or reboot.
- Fork a descendant that closes the lease, daemonizes and outlives its direct
  parent; check normal exit, cancellation, timeouts, supervisor disconnect,
  systemd failures and exact invocation matching. Show that uncertain or active
  jobs are skipped. Exercise outside processes holding or opening files; prove
  the selected isolation blocks them, or demonstrate that cooperative mode
  retains jobs when its preconditions cannot be assured.
- Race concurrent creation, completion and maintenance; test lock and marker
  replacement, renamed roots, path swaps, symlinks, same-device bind mounts,
  cross-device mounts, hardlinks, special files, deep or large trees, changed
  entries, permissions and incomplete scans. Sentinels outside the fixture
  must remain unchanged. Test on each filesystem supported for cleanup.
- Test clock rollback, invalid configuration, missing or corrupted metadata,
  incomplete output promotion, failure evidence, pinned jobs, stale services,
  unavailable accounting and full disks. Every uncertain case is retained and
  reported; receipt failure cannot silently certify a successful cleanup.
- Measure guest and Windows host free space and VHD allocation independently
  with disposable data. Verify supported reclamation separately; no amount of
  deleted logical bytes is evidence of equivalent physical host reclamation.

The eventual implementation also needs independent host and guest thresholds,
peak-build estimates, measured cache reuse, bounded workspace and cache policy,
and a documented recovery workflow. Until their behavior and integration are
verified, this design does not satisfy the programme's permanent maintenance
requirement.
