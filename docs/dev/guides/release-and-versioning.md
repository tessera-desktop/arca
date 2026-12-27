# Release and versioning

All six workspace members inherit `workspace.package.version` from the root
manifest. Ship the `arca` binary. The `arca-ui`, `arca-engine` and `arca-xdg`
libraries form its production dependency graph. The remaining members,
`test-support` and `arca-tests`, are private test packages.

## Prepare a release

Use a canonical checkout without the [local Optics patch](local-worktree.md).
A patched lockfile resolves local paths and cannot reproduce a release.

1. Set the workspace version and the versions of all four internal path
   dependencies, including `test-support`, in the root manifest.
2. Check the Optics Git tag against `OPTICS_TAG` in the CI workflow. Build
   the matching native libraries as described in [setup](setup.md).
3. Run `cargo metadata --format-version 1 >/dev/null` and review the lockfile
   diff. Each Optics package should have the same tagged Git source and commit.
4. Move the unreleased changes into a dated entry in `CHANGELOG.md`. Update
   the AppStream release history in `assets/org.tessera.Arca.metainfo.xml`.

## Verify the candidate

Run the checks from the workspace root. The [testing guide](testing.md)
explains the isolated end-to-end runner and the UI arena and latency checks.

```bash
sh scripts/optics-release-ref.sh Cargo.toml
cargo metadata --locked --format-version 1 >/dev/null
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo nextest run --locked --workspace --profile ci
cargo test --locked --workspace --doc
cargo test --locked -p arca-tests --no-default-features
for check in cli config keys links tests; do
    python3 scripts/check-docs.py "$check" || exit 1
done
desktop-file-validate assets/*.desktop
appstreamcli validate --no-net assets/org.tessera.Arca.metainfo.xml
```

With both library types available, check shared linkage first so the final
binary contains the static Optics archives. The offline build assumes the
dependency cache has been populated by the preceding checks.

```bash
OPTICS_DYNAMIC=1 cargo build --locked --release -p arca
scripts/check-optics-link.sh --expect dynamic target/release/arca
OPTICS_DYNAMIC=0 cargo build --offline --locked --release -p arca
scripts/check-optics-link.sh --expect static target/release/arca
strip --strip-debug target/release/arca
scripts/check-optics-link.sh --expect static target/release/arca
scripts/test-check-optics-link.sh target/release/arca
```

Complete the [Wayland acceptance checks](acceptance.md) and verify the
[distribution packages](packaging.md) against this candidate. Review the
release commit and create an annotated `v<workspace version>` tag only after
these checks pass.
