# Security

## Report a problem

Please don't open a public issue. Use [Report a vulnerability](../../security/advisories/new), which only the maintainer can read. Say which version you use, what happens, and how to repeat it.

Only the [latest release](../../releases/latest) gets fixes.

## Check your download

Download only from this repository's [releases](../../releases). GitHub builds every file there from the code you see, and signs a record of that. With the [GitHub command line tool](https://cli.github.com):

```
gh attestation verify <file> --repo affan-jamal/whats-using-it
```

Without it, compare the file with `SHA256SUMS.txt` in the same release: `Get-FileHash <file>` on Windows, `shasum -a 256 <file>` on a Mac.

## What the app can do

- It never connects to the internet, and it doesn't update itself.
- It runs with your normal rights. Only **Check as administrator** asks Windows for more, and only for that window.
- It closes, deletes, moves or renames something only after you confirm it.
- On Windows it loads Windows' own libraries only from the system folder, not from the folder it is in.
