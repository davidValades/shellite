# Code signing policy

**The programs are not signed yet.** Until they are, every release has its checksums in `SHA256SUMS.txt` and an attestation of
GitHub that says which commit it was built from:

    gh attestation verify shellite.exe --repo davidValades/shellite

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

This is what will hold once they are signed.

## What is signed

`shellite.exe` and `shellite-files.exe`, as [`release.yml`](../.github/workflows/release.yml) builds them on GitHub from a tag of
this repository. Nothing that was built on somebody's own computer, and nothing of others. Both say *Shellite* and the same version
under *Properties → Details*.

Both are modified versions of other projects: [Smooth](https://github.com/fursonek/smooth) and
[WinRust](https://github.com/HuhDept/WinRust). Their authors neither sign nor check what is released here.

## Who does what

| | |
|---|---|
| Commits and reviews | [David Valadés](https://github.com/davidValades) |
| Reviews what others send | David Valadés, before it is merged |
| Approves each signature | David Valadés, by hand, for every release |

Whoever can do any of this has to use a second factor, on GitHub and where the signing happens.

## What the programs do to a computer

- They are installed for one user, without administrator rights, under `%LOCALAPPDATA%\Programs\Shellite`.
- They start when that user signs in. *Settings → General* turns it off.
- Shellite takes the place of Explorer only when asked: with the switch in the settings, with `shellite --desktop on` or with
  `install.ps1 -ReplaceExplorer`. It writes the `Shell` value of that user under `Winlogon`, and holding <kbd>Shift</kbd> while
  signing in brings Explorer back. [What else brings it back](../README.md#explorer-always-comes-back).
- *Windows Settings → Apps → Shellite* removes everything and gives the place back.

## Privacy

What the programs send, and to whom, is under [Privacy](../README.md#privacy) in the README.

## Something is wrong

A signed file that does what it should not, or is not from here: please open an
[issue](https://github.com/davidValades/shellite/issues).
