<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Security policy

## Reporting a vulnerability

Report privately through
[GitHub's private vulnerability reporting](https://github.com/Spacecraft-Software/copy/security/advisories/new)
or by email to <Mohamed.Hammad@SpacecraftSoftware.org>. Never report a security
problem in public. Include the version or commit, the steps to reproduce it, and
the impact you expect.

You will get an acknowledgment within **14 days**. This is a hobby project, so no
fix date is promised. Lost or corrupted files come first.

## Scope

In scope: the `copy` and `move` programs, `install.sh`, and the package
definitions in this repository. Silent data loss counts as a security problem.

Out of scope: the original [cpx](https://github.com/11happy/cpx), and published
vulnerabilities in dependencies. Report those to their own projects, but do tell
us if `copy` is affected.

## Supported versions

| Version | Supported |
|---|---|
| `spacecraft` branch | Yes; fixes land here first |
| Latest release | Best effort |
| Anything older | No, and fixes are not backported |

**Releases up to v0.1.5 can lose data**, for example when a file is copied onto
itself. The fixes are on the `spacecraft` branch and in no release yet.

## Disclosure and credit

Please allow **90 days** from the acknowledgment before you publish. After the
fix ships, or after 90 days, the finding is published as a GitHub security
advisory. Reporters are credited there and in `CHANGELOG.md` unless they prefer
to stay anonymous.
