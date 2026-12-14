# Public desktop release gates

Do not change repository visibility or publish binaries until the maintainer
has approved the source and artifact set.

## Source and reporting

- [ ] Review the current tree and the Git refs intended for publication. Review
  any ignored or skipped objects separately; never publish build caches,
  user profiles, authenticated URLs, private servers, or private credentials.
- [ ] Verify the repository ownership and funding links. Enable and confirm
  a private security reporting route before inviting public reports.
- [ ] Review the package notices and the licenses for each bundled component.
  Record where each native dependency came from and how to obtain its source.

## Acceptance checks

- [ ] On a clean checkout, build with the locked dependencies and record the
  commit, toolchain, architecture, and relevant native library versions.
- [ ] Run desktop and provider fixture tests. Separately test GPU playback,
  graphics shader paths, and real provider authentication on approved accounts.
- [ ] Test migrations and profile/storage behavior in a disposable profile.
  Never substitute a personal profile for a fixture.

## Linux artifacts

- [ ] Build the primary native Arch package and verify its metadata, dependencies,
  file ownership, checksum, install, upgrade, and removal on a clean Arch system.
- [ ] Build the AppImage on the declared oldest Linux baseline. Verify its ELF
  requirements and run it on that baseline as well as a current Linux desktop.
- [ ] Record compressed download sizes separately from installed sizes and build
  cache use; attach checksums to the exact verified distribution files.

Follow the [packaging guide](../../packaging/README.md) for individual targets.
