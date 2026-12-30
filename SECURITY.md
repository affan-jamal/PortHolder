# Security

## Report a problem

Please don't open a public issue. Use [Report a vulnerability](../../security/advisories/new), which only the maintainer can read. Say which version you use, what happens, and how to repeat it.

Only the [latest release](../../releases/latest) gets fixes.

## Check your download

Download only from this repository's [releases](../../releases). GitHub builds every file there from the code you see, and signs a record of that. With the [GitHub command line tool](https://cli.github.com):

```
gh attestation verify <file> --repo affan-jamal/PortHolder --signer-workflow affan-jamal/PortHolder/.github/workflows/release.yml
```

Without it, compare the file with `SHA256SUMS.txt` in the same release: `Get-FileHash <file>` on Windows, `shasum -a 256 <file>` on a Mac.

## What the app can do

- It has no code to go online, and it doesn't update itself. Only if you ask about a file on a network drive does Windows contact that drive.
- It runs with your normal rights. Only **Check as administrator** asks Windows for more, and only for that window.
- It closes, deletes, moves or renames something only after you confirm it. If the place was swapped for another one while it waited, it does nothing.
- What other programs send to its administrator window is only filled in. You decide whether to look.
- On Windows it loads Windows' own libraries only from the system folder, not from the folder it is in.

## What it can't do

It is one file that any program of yours can replace, as with everything you keep in Downloads. Windows' question before **Check as administrator** can't tell the difference, because the file isn't signed yet. If you think something harmful is already on your PC, download it again first.
