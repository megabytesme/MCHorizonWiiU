# Builder 0.6.1 development candidate

This candidate adds a read-only WSL storage preflight and an opt-in systemd
build supervisor. It retains the hosted recipe contract introduced in 0.6.0.
The storage doctor reports host backing-volume and optional guest metrics; it
does not clean or compact storage. The supervisor monitors selected paths and
stops its service when storage checks fail.

The host test suite covers the preflight, archive contents and supervisor,
including systemd descendant shutdown in WSL. This is a development candidate;
catalog registration and publication are separate steps.
