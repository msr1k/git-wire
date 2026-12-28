# TODO (after v1.10.0)

The completed features from the v1.8.0 baseline are documented in the README
changelog. Remaining work:

- [ ] **Make sync replacement atomic where possible (`src/sync.rs`)**
  `SyncPlan` checks source traversal and protected paths before changing a
  destination, but a failure while copying can still leave a partial update.
  Stage the replacement and rename it into place where the filesystem permits.
