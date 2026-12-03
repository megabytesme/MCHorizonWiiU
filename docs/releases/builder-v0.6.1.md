# Builder 0.6.1 development candidate

This candidate adds a read-only WSL storage preflight and an opt-in systemd
build supervisor. It retains the hosted recipe contract introduced in 0.6.0.
The storage doctor reports host backing-volume and optional guest metrics; it
does not clean or compact storage. The supervisor monitors selected paths and
stops its service when storage checks fail.

The host test suite covers the preflight, archive contents and supervisor,
including systemd descendant shutdown in WSL. This is a development candidate;
the unsigned catalog entry targets the historical hosted recipe and is not an
RC70 nightly recipe or a published release. The present checkout differs from
the historical client 0.7.0 inventory, so its full workflow selection still
fails client verification. Use an independently verified matching client
checkout for that tuple. RC70 native reconstruction requires its separate
nightly recipe and toolchain qualification.
