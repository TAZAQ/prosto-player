# Prosto Player policies

## Code signing policy

The Windows releases through v0.1.10 have no Authenticode signature. Prosto Player is seeking approval from the SignPath Foundation. The following credit will apply only to releases signed under this program.

> Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

[@TAZAQ](https://github.com/TAZAQ) is the sole maintainer, committer, reviewer and signing approver. The maintainer reviews external contributions before merging, uses two-factor authentication and will manually approve each signing request after checking its source tag and [GitHub Actions build](../.github/workflows/build.yml).

Signing requests will cover only the player and installer built from this repository. The installer and portable ZIP also include an upstream [libmpv DLL](https://github.com/zhongfly/mpv-winbuild), which is outside the scope of our signing requests.

### Linux packages and release checksums

Starting with v0.1.5, the project signs the [APT repository metadata and release checksums](../packaging/apt/README.md) with its OpenPGP signing subkey. These signatures do not establish an Authenticode publisher in Windows.

## Privacy policy

Prosto Player has no telemetry or automatic update checks. It does not send files, playback history or personal data to other systems unless explicitly requested by the user. The player uses libmpv to play local media. When another file is opened, its path is passed to the running player over a loopback connection (`127.0.0.1`) on the same computer. The playlist is kept in memory. The selected interface language is saved locally in the user profile.
