# The Microsoft Store package

The Store signs the app for free, so people get no "unknown publisher" warning, and it updates by itself.

## Once

1. Register as an individual developer at [Partner Center](https://partner.microsoft.com/dashboard). It is free.
2. Create an app and reserve the name "What's using it?".
3. Open **Product management > Product identity** and copy the three values into `identity.json`:

   | Partner Center | identity.json |
   |---|---|
   | Package/Identity/Name | `Name` |
   | Package/Identity/Publisher | `Publisher` |
   | Package/Properties/PublisherDisplayName | `PublisherDisplayName` |

If the name is taken, reserve another one and also change it in both `DisplayName`s in `AppxManifest.xml`.

## Every version

1. Raise `version` in `rust/Cargo.toml`, `rust/menu/Cargo.toml` and `mac/Cargo.toml`.
2. Run `powershell -ExecutionPolicy Bypass -File store\package.ps1`. It says at the top what it needs. Or push a version tag: GitHub then builds the same file, under **Actions**, as `for-the-store`.
3. Upload `dist\WhatsUsingIt.msixbundle`. The texts for the form are in [LISTING.md](LISTING.md).

## Try the package on your own PC

Turn on **Developer Mode** in Windows' settings, then run this from the project folder after building:

```
Add-AppxPackage -Register build\store\x64\AppxManifest.xml
```

Uninstall it from the Start menu afterwards.

The app icon and the Store logos come from `icons.py`, which needs Python and Pillow. It only has to run again if you change the icon. The small icons inside the app are something else: see `rust/icons/make.py`.
