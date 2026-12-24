# Prosto Player policies

<a id="code-signing-policy"></a>

## Release signatures

### Windows

The Windows installer and portable ZIP have no Authenticode signature, so Windows may show “Unknown publisher”. Both include an upstream [libmpv DLL](https://github.com/zhongfly/mpv-winbuild) that is not built from this repository.

### Linux packages and release checksums

Starting with v0.1.5, the project signs the [APT repository metadata and release checksums](../packaging/apt/README.md) with its OpenPGP signing subkey. These signatures do not establish an Authenticode publisher in Windows.

## Privacy policy

Prosto Player has no telemetry or automatic update checks. It does not send files, playback history or personal data to other systems unless explicitly requested by the user. The player uses libmpv to play local media. When another file is opened, its path is passed to the running player over a loopback connection (`127.0.0.1`) on the same computer. The playlist is kept in memory. The selected interface language is saved locally in the user profile.
