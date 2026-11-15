# Offline guest-test parser

Unmodified pure-Python `yaml` package and LICENSE from upstream PyYAML 6.0.3.
`provenance.json` records the PyPI source archive URL, its published SHA-256,
and the SHA-256 of every extracted upstream file. `test_guest.py` verifies these
bytes before adding this directory to its test process's import path.

The accepted CI image predates python3-yaml. Keeping this real parser with the
filesystem tests permits complete YAML tests without network access, skipped
checks, a stub parser, or a host runner refresh. This directory is not packaged
in the application release. Production guests still need the reviewed PyYAML 6
package; the CI Dockerfile also installs that package for future image builds.
