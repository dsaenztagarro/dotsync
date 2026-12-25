# 0014. The release binary is built and gated on an Apple Silicon Mac

**Status:** Accepted · **Scope:** CI, the release path (`make release`, `.github/workflows/ci.yml`) · **Decision:** CI runs the gate on Linux only; the macOS gate and the Apple Silicon release binary are both produced by `make release` on the maintainer's Mac, from the checked-out tag.

[ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md) left the release path open once GoReleaser went.
This records where the release binary is built, and where macOS is gated, since the two turned out to be the same question.

## Context

dotsync is a local development tool with one maintainer, who works on an Apple Silicon Mac, and one shipped platform, `aarch64-apple-darwin`.
CI ran `make gate` on `ubuntu-latest` and `macos-latest`.
Hosted macOS arm64 runners are capacity-constrained: a job often waits out GitHub's queue, about fifteen minutes, and is cancelled without running a step.
Each time, a pull request showed red for reasons unrelated to the change, and a re-run was the only remedy.
A release workflow building the binary on the same runners would hold a release behind the same queue.

What macOS gating catches that Linux does not is a darwin-only build or test failure.
The maintainer's machine is the shipped platform itself, and every change is already built and tested there before it is pushed.

## Decision

```
pull request   -->  CI: make gate on ubuntu-latest
release tag    -->  make release on an arm64 Mac:
                      refuse another platform, a dirty tree, an untagged HEAD
                      make gate                      (the macOS gate)
                      cargo build --release --locked
                      refuse a binary whose --version is not the tag's
                      tar + sha256, gh release create (if missing) + upload
```

- CI never runs on macOS.
- `make release` is the only way the binary is published, and it gates macOS on the way.
- Asset names carry no version, so `releases/latest/download/<name>` is a stable URL for the README's install commands.

The steps are in the [releasing guide](../../guides/releasing.md).

## Alternatives considered

- **Keep macOS in CI and retry a job no runner picked up.** A `workflow_run` workflow can rerun a run whose job was cancelled with no steps. It turns a red pull request into a slow one, up to an hour, and still gates every pull request on a pool that is out of the project's hands. Rejected: the cost lands on every change to protect against a failure the maintainer's machine already catches.
- **Build the release binary in a tag-triggered workflow on a hosted macOS runner.** Reproducible and independent of the maintainer's machine, but it waits on the same queue. Rejected for now; it becomes the better choice when a second maintainer publishes releases, or when macOS runner capacity stops being a problem.
- **Cross-compile for darwin from Linux.** Needs an Apple SDK on the Linux runner and still gates nothing on macOS. Rejected.

## Consequences

- Pull requests no longer wait on macOS runners; CI is one Linux job.
- A darwin-only regression is caught on the maintainer's machine during development, or at the latest by `make release`, not by CI. A pull request from someone without a Mac is not gated on macOS before merge.
- The binary is as trustworthy as the machine that built it: built from the tag's clean tree with `--locked`, and checked against the tag's version, but not reproduced by an independent builder.
- Publishing needs `gh` signed in with write access on that machine.
- Other platforms still build from source; adding one means a target in `make release` or a runner that can build it.

## References

- [ADR 0006](0006-port-to-rust-on-the-shared-terminal-widgets.md), which left the release path open.
- [Releasing guide](../../guides/releasing.md).
- Issue #42, pull request #43.
