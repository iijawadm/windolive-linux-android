# Code signing policy

Free code signing for the Windows installer is applied for with the
[SignPath Foundation](https://signpath.org). Until it is granted, releases are
not code-signed; Windows SmartScreen then shows "Unknown publisher", and each
download can be checked against `SHA256SUMS` from the same release.

Once signing is in place: free code signing provided by [SignPath.io](https://signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

## What is signed

Only binaries built from this repository's own source by the
[release workflow](.github/workflows/release.yml) on GitHub-hosted runners:
`windolive-windows.exe` and the `Windolive-windows-x64.msi` installer. The bundled python.org embeddable
Python keeps its own Python Software Foundation signature and is not re-signed.

## Team roles

| Role | Members |
|---|---|
| Committers and reviewers | [mustafabushra](https://github.com/mustafabushra) |
| Approvers (each signing request) | [mustafabushra](https://github.com/mustafabushra) |

Changes from people outside the team are reviewed by a committer before they
are merged. Every signing request is approved by hand. All team members use
multi-factor authentication on GitHub and SignPath.

## Privacy

See [PRIVACY.md](PRIVACY.md). WINDOLIVE does not send any information to other
networked systems unless the user asks for it: the screen, text and voice go
only to the model providers the user chooses, and nothing goes anywhere with a
local model.
