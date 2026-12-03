# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

This policy covers the Windows executables of gitti and gitty (`gitti.exe`, `gitty.exe`)
published on the [releases page](https://github.com/sneffets/gitti/releases). They are signed
only when they were built by this repository's release workflow
([`.github/workflows/release.yml`](.github/workflows/release.yml)) on GitHub-hosted runners
from a version tag of this repository; SignPath verifies that origin for each signing request.
Nothing else is signed with this certificate: no third-party programs and no builds made
outside that workflow.

## Team roles

- Committers and reviewers: [sneffets](https://github.com/sneffets)
- Approvers: [sneffets](https://github.com/sneffets)

Committers may change the source code without further review. Every change proposed by
someone else (a pull request) is reviewed by a committer before it is merged — this includes
the build scripts and the workflow, which decide what ends up in a signed file. Each signing
request is approved by hand on SignPath by an approver. All team members use multi-factor
authentication for GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless
specifically requested by the user or the person installing or operating it.

In detail: gitti and gitty run the git command-line program on the repositories you open. git
talks to the remotes you configure (fetch, pull, push) when you ask it to, with your own
credentials and settings. gitti asks a code hosting server's public API (GitHub, GitLab, Gitea,
Forgejo) for someone's public signing keys only when you request that to check commit
signatures, and opens a remote's web page in your browser only when you choose to. There is no telemetry, no update
check and no crash reporting.

## Verifying a download

Every release file also has a build provenance attestation and a line in `SHA256SUMS`; see
[RELEASING.md](RELEASING.md#verifying-a-download).
