# Updater fixtures

Keys and signatures for the tests that hold Tonarius's updater signatures to
their form: what the release's signing (`scripts/release-lib.ps1`
`New-UpdaterSignature`, OpenSSL and the release scripts) makes is what
`desktop/updater.rs` takes, and a key in the form the Tauri CLI writes is one it
signs with. Every key here is a throwaway made for these tests: no Tonarius
trusts one, and nothing but these fixtures was ever signed with them.

- `setup.b64`: a stand-in for an installer. Its decoded bytes are what is
  signed below. The base64 keeps scanners from mistaking the fixture's leading
  `MZ` for an executable.
- `tauri.key`, `tauri.key.pub`: a key pair `tauri signer generate` (Tauri CLI
  2.12.5) wrote with an empty password
  (base64 of a minisign secret key file, encrypted with scrypt; base64 of the
  public key file). The release-lib tests sign with it.
- `password.key`, `password.key.pub`: a pair in the same form with the password
  `tonarius fixture password`.
- `unicode.key`, `unicode.key.pub`: a pair in the same form with the password
  `T\u{F6}narius \u{2014} \u{43A}\u{43B}\u{44E}\u{447} \u{1F511} fixture` (Latin,
  a dash, Cyrillic and an emoji: past ASCII and any ANSI code page), for the
  test that the release's signing opens a key with such a password from its
  UTF-8 bytes.
- `release-1.1.0.sig`: what the release's signing makes with `tauri.key` over
  the decoded setup named `tonarius_1.1.0_x64-setup.exe`, for 1.1.0 and the core
  `0123456789abcdef`, dated 1798700400, as a release's `.sig`. Its Ed25519
  signatures are RFC 8032's deterministic ones, so `release-lib.test.ps1` makes
  it again byte for byte; `desktop/updater.rs` checks it as the updater does.
- `release-1.1.0.chosen-nonce.sig`: the same release signed with the same key on
  the same date by a signer that picked its nonces at random. Valid, and refused
  by the release's check against RFC 8032 (`release-lib.test.ps1`).

The two pairs with a password were made with the release scripts: the body of
`New-UpdaterKeyPair`, which makes one with an empty password, run with the
password in its place, and each opened again by `Read-UpdaterSecretKey`.

`release-1.1.0.sig` was made as the release-lib tests make it again:

```powershell
. ./scripts/lib.ps1; . ./scripts/release-lib.ps1
$openssl = Get-OpenSsl -ForKey
$key = Read-UpdaterSecretKey $openssl (Get-Content src-tauri/fixtures/updater/tauri.key -Raw) ''
$setup = [Convert]::FromBase64String((Get-Content src-tauri/fixtures/updater/setup.b64 -Raw))
[IO.File]::WriteAllBytes('<dir>/tonarius_1.1.0_x64-setup.exe', $setup)
(New-UpdaterSignature -OpenSsl $openssl -Key $key -Path <dir>/tonarius_1.1.0_x64-setup.exe -Version 1.1.0 `
    -Fingerprint 0123456789abcdef -Work <dir> -Now { [DateTimeOffset]::FromUnixTimeSeconds(1798700400) }).Signature
```

`release-1.1.0.chosen-nonce.sig` takes its first and third lines from it. Its
two signatures are Ed25519 worked out on big integers in a script (not kept):
with `r` 64 random bytes mod L, `R = r·B` and
`S = r + SHA-512(R ‖ A ‖ M)·s mod L`, over the installer's BLAKE2b-512 and then
over that signature with the trusted comment. OpenSSL verified both.

## Setup header

`setup.head.b64` is the start of a real NSIS setup, for `desktop/updater.rs`'s
test that the updater takes one (`is_nsis_setup`): the first 1024 bytes of a
setup `scripts/build-windows.ps1 -Installer` made of
`windows/installer.nsi` with makensis 3.11 (its DOS and PE headers and section
table), then the 28 bytes of NSIS's first header, read where the sections' data
ends. The test lays them out again with zeros for the rest. It is kept in
base64, since a scanner takes the bare bytes for a program in the repository.

Taken with PowerShell, `$end` being where the sections' data ends (the
largest PointerToRawData + SizeOfRawData in the section table):

```powershell
$fs = [IO.File]::OpenRead($setup); $b = [byte[]]::new(1052)
[void]$fs.Read($b, 0, 1024); $fs.Position = $end; [void]$fs.Read($b, 1024, 28); $fs.Close()
[IO.File]::WriteAllText($out, [Convert]::ToBase64String($b))
```
