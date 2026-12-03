# Builder 0.6.2 development candidate

Heavyweight WSL build and source preparation commands now start under a
systemd user service. It checks the WSL root, the Windows backing volume,
and the configured output, cache and temporary locations before work and
every 30 seconds. Nested commands reuse the same service after verifying
its invocation and the monitored paths and reserves. This includes the
fixed-path wrapper's bind-mounted output. A failed check or loss of the
caller stops the supervised build and its descendants in the service.

See the [builder guide](../builder.md) for WSL prerequisites. The workflow
and fixed-path wrapper still offer `--supervise` on native Linux. Storage
checks do not delete build data or reclaim VHD space.

The host tests exercised service reuse across a real bind mount, rejection
of forged or insufficient supervision, and termination on storage failure
or caller disconnect. This candidate retains the hosted 0.6.0 recipe contract.
The unsigned development catalog pins this builder; its verified workflow
requires a checkout that matches the selected client inventory. The separate RC70
nightly recipe and its toolchain qualifications are unchanged.
