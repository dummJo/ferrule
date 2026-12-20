# Authenticity: where a revision came from, and whether a package is intact

This page separates two questions that are often mixed up:

1. **Origin.** Was this revision published by the Ferrule author? A signed Git tag can answer this, if you hold a
   trusted copy of the signer's key fingerprint.
2. **Integrity.** Is this package byte for byte what was built? `SHA256SUMS` can answer this, and nothing more.

Neither check grants permission to use the software. Use, copying and modification still need written permission under
[`LICENSE`](../LICENSE) and [PERMISSION.md](PERMISSION.md). Neither check stops anyone from copying or analyzing a
build, which [PROTECTION.md](PROTECTION.md) covers.

## Status on 2026-12-20: signed releases are not active

Facts read from the local checkout and from public GitHub endpoints on this date:

| Observation | Result |
| --- | --- |
| `git config --get user.signingkey` on the maintainer machine | exit 1: no signing key configured |
| `https://api.github.com/users/dummJo/ssh_signing_keys` (public) | 0 keys |
| `https://api.github.com/users/dummJo/gpg_keys` (public) | 0 keys |
| `gh release list -R dummJo/ferrule` | empty |
| Tags in `dummJo/ferrule` (API) | 0 |

This does not show that the author has no private key; it shows that no signing key is configured or published
where it could be checked. The setup is waiting for the author (see the plan below). Until a signed tag and a signed
manifest exist, **no revision and no package can be authenticated by signature**. A package whose `SHA256SUMS` matches
proves only that its files match that list. Do not describe any current package as "verified" or "authentic".

## Layer 1: origin of a revision (signed tag)

What it proves: the tag object was signed by the holder of a private key, and the tag points to a specific commit. If
you trust that key as the author's, the commit and its whole history are the revision the author tagged.

What it does not prove: that the key belongs to the author, unless you obtained its fingerprint from a channel you
trust and that an attacker who controls the repository cannot also edit. A fingerprint printed only in this
repository is weak evidence, because the same attacker could change it. A GitHub "Verified" badge shows that the
signature matches a key registered on the account; it is GitHub's assessment, not an independent trust anchor.

Once a signed tag exists, with an SSH signing key (the author publishes `dummJo-signing.pub` and its fingerprint):

```sh
# allowed_signers holds one line: dummJo namespaces="file,git" <key type> <public key>
git -c gpg.ssh.allowedSignersFile=allowed_signers verify-tag v0.1.0
ssh-keygen -lf dummJo-signing.pub      # compare this fingerprint with the one published out of band
git rev-parse "v0.1.0^{commit}"         # the commit the signed tag points to
git rev-parse HEAD                      # must be the same commit you are about to build
```

Require all of: a "Good signature" line, a fingerprint equal to the one you trust, and the commit you build equal to the
tagged commit. With a GPG signing key instead, import the key, check `gpg --fingerprint <fingerprint>` against the
trusted fingerprint, then run `git verify-tag v0.1.0`. "Good signature" from a key you have not matched to a
fingerprint is not enough.

These commands have **not been run**: no signed tag exists yet, so there is nothing to verify.

Commits before the first signed tag, including every commit under the earlier MIT license (up to `f7b2c2c`), carry no
author signature and cannot be authenticated this way.

## Layer 2: package integrity (`SHA256SUMS`)

`python scripts/package_release.py` writes three files: the ZIP, `contents.json` (path, size and SHA-256 of every ZIP
member) and `SHA256SUMS` (digests of the ZIP and of `contents.json`). Check a downloaded package against `SHA256SUMS`
in the same directory:

```sh
sha256sum -c SHA256SUMS                  # Git Bash, Linux, macOS (shasum -a 256 -c on macOS)
```

```powershell
Get-FileHash -Algorithm SHA256 *.zip, contents.json   # compare each Hash with SHA256SUMS, ignoring case
```

```sh
python - <<'EOF'
import hashlib, pathlib
for line in pathlib.Path("SHA256SUMS").read_text().splitlines():
    digest, name = line.split("  ", 1)
    print(name, hashlib.sha256(pathlib.Path(name).read_bytes()).hexdigest() == digest)
EOF
```

Test result on 2026-12-20, using a package produced by `scripts/package_release.py` from this checkout (seven members):
`sha256sum -c` printed `OK` for the ZIP and `contents.json` and exited 0; PowerShell and the Python snippet gave the same
digests; appending one byte to `contents.json` made `sha256sum -c` print `FAILED` and exit 1.

What this proves: the files you hold match the list you hold. What it does not prove: who wrote the list. Anyone who can
replace the package can replace `SHA256SUMS` next to it. A checksum is also not evidence that a binary was built from
the tagged source; independently compiled binaries are not identical (see [PROTECTION.md](PROTECTION.md)).

## Binding a package to the publisher

A package is tied to the publisher only when the checksum manifest is itself authenticated by a trusted signer. Two
workable designs; either needs the signer key from Layer 1:

- **Sign the manifest.** Sign `SHA256SUMS` with the same key, publish `SHA256SUMS.sig` beside it, and verify the
  signature first, then the checksums. Because `SHA256SUMS` lists `contents.json`, one signature covers the ZIP, the JSON and
  every member listed there.
- **Anchor the digest in a signed tag.** Put the SHA-256 of `SHA256SUMS` in the signed tag message and compare it after
  verifying the tag. The drawback: binaries are not reproducible, so the package must be built before the tag is
  created, and a rebuild needs a new tag.

Verification of a signed manifest, once one exists (SSH key; not yet run):

```sh
ssh-keygen -Y verify -f allowed_signers -I dummJo -n file -s SHA256SUMS.sig < SHA256SUMS
sha256sum -c SHA256SUMS
```

Both commands must succeed. If only the second one is available, you have integrity and no origin.

## Plan for the author (not executed; every step needs the author's decision)

None of these commands has been run by anyone on this project's behalf. They create keys, change the GitHub account
and publish, so they are the author's to run.

1. Create a dedicated signing key with a passphrase, and keep the private key off shared machines:
   `ssh-keygen -t ed25519 -C "dummJo ferrule signing" -f ~/.ssh/dummJo-signing`
2. Tell Git to use it: `git config --global gpg.format ssh`, `git config --global user.signingkey ~/.ssh/dummJo-signing.pub`.
   Use a repository-level setting instead if the key should apply to Ferrule only.
3. Register the public key on the GitHub account as a signing key (this changes the account and needs a token scope):
   `gh auth refresh -s admin:ssh_signing_key`, then `gh ssh-key add ~/.ssh/dummJo-signing.pub --type signing`.
4. Publish the key fingerprint (`ssh-keygen -lf ~/.ssh/dummJo-signing.pub`) on at least one channel other than this
   repository, for example the GitHub profile README, and add it to this page.
5. Build the package from a clean checkout of the intended commit (`python scripts/package_release.py`), then sign the
   manifest: `ssh-keygen -Y sign -f ~/.ssh/dummJo-signing -n file SHA256SUMS`.
6. Create the signed tag: `git tag -s v0.1.0 -m "Ferrule 0.1.0"`, check it with `git verify-tag v0.1.0` and push only that tag.
7. Create the release and attach the ZIP, `contents.json`, `SHA256SUMS` and `SHA256SUMS.sig`; make sure the
   release notes do not claim more than this page says.
8. Re-run the verifier commands above from a different machine with only the published fingerprint, then update the
   Status table here.

Key loss or exposure: publish a revocation notice in the same out-of-band channel and sign later tags with a new key.
Tags signed with the old key then stay valid only for the period before the exposure.

## What this does not do

- It does not stop copying, analysis or reverse engineering of the source or of a binary.
- It does not give permission to use the software; only written permission under `LICENSE` does.
- It does not prove the code is free of defects or vulnerabilities, only who signed which bytes.
- It authenticates nothing until the author completes the plan above.
