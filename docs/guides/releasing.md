# Releasing

A release is a version tag on `master` and a GitHub release carrying the Apple Silicon binary.
The binary is built and gated on an Apple Silicon Mac, never on a hosted runner ([ADR 0014](../architecture/decisions/0014-the-release-binary-is-built-and-gated-on-an-apple-silicon-mac.md)).

```
merged work on master
   |
   v
/sdlc:release        version from the commit types, CHANGELOG entry, annotated vX.Y.Z tag
   |
   v
git push origin vX.Y.Z
   |
   v
git checkout vX.Y.Z && make release      on an arm64 Mac
   |   make gate                          <-- the macOS gate
   |   cargo build --release --locked
   |   --version must carry X.Y.Z
   |   target/dotsync-aarch64-apple-darwin.tar.gz + .sha256
   v
GitHub release vX.Y.Z (created when missing) with both assets
```

## Steps

1. Cut the release with `/sdlc:release`: it picks the version, writes the CHANGELOG entry and creates the annotated tag.
2. Push the tag: `git push origin vX.Y.Z`. CI runs the Linux gate on `master` as usual; nothing runs on the tag.
3. Check the tag out and publish:

   ```sh
   git checkout vX.Y.Z
   make release
   git checkout master
   ```

   It ends on `released dotsync-aarch64-apple-darwin.tar.gz to vX.Y.Z`.
4. Check the release page lists `dotsync-aarch64-apple-darwin.tar.gz` and its `.sha256`, then run the README's Installation commands on any Mac: they read `releases/latest/download/`, so they fetch what you just published.

`gh` must be signed in with write access to the repository.

## When `make release` refuses

| It says | Do |
|---|---|
| run it on an arm64 Mac | The binary is the Apple Silicon one; publish from an Apple Silicon Mac. |
| working tree has changes | Commit or stash them: the binary must be the tag's bytes. |
| HEAD is not on a tag | Check out the release tag. |
| `--version` does not carry the tag | The tag and `Cargo.toml` disagree: fix the version and re-tag before publishing. |
| `gh release create` fails on `--verify-tag` | The tag is not pushed: `git push origin vX.Y.Z`. |

A failure in `make gate` stops before anything is built or uploaded.
Running `make release` again is safe: the release is reused and the assets replaced.

## A tag from before `make release`

A tag older than this target has no `release` in its Makefile.
Run the current Makefile against the tag's tree:

```sh
git fetch origin master
git checkout vX.Y.Z
make -f <(git show origin/master:Makefile) release
git checkout master
```
