# Builds the package for the Microsoft Store: dist\WhatsUsingIt.msixbundle, for normal and ARM PCs.
# Needs Rust and the Windows SDK. For ARM it also needs either Visual Studio's ARM64 build tools,
# or: cargo install xwin; xwin --accept-license --arch aarch64 splat --output $env:LOCALAPPDATA\xwin
# The Store signs the package itself, so there is nothing to sign here.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = "$root\build\store"
$tools = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1 | ForEach-Object DirectoryName
if (-not $tools) { throw 'The Windows SDK is missing.' }
function Invoke-Tool { $program, $rest = $args; & $program @rest; if ($LASTEXITCODE) { throw "$program stopped with error $LASTEXITCODE" } }

$identity = Get-Content "$PSScriptRoot\identity.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$version = [regex]::Match((Get-Content "$root\rust\Cargo.toml" -Raw), '(?m)^version = "(.+)"').Groups[1].Value
if ($identity.Name -like 'PUT-*') { Write-Warning 'store\identity.json still has example values. The Store will refuse this package; it is only good for trying the build.' }

if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force "$work\packages", "$root\dist" | Out-Null

$xwin = "$env:LOCALAPPDATA\xwin"
if (Test-Path "$xwin\crt\lib\aarch64") {
  $env:CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER = 'rust-lld'
  $env:CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_RUSTFLAGS = "-Ctarget-feature=+crt-static -Clink-arg=/ignore:4099 -Lnative=$xwin\crt\lib\aarch64 -Lnative=$xwin\sdk\lib\ucrt\aarch64 -Lnative=$xwin\sdk\lib\um\aarch64"
}
foreach ($kind in @('x64', 'x86_64-pc-windows-msvc'), @('arm64', 'aarch64-pc-windows-msvc')) {
  $architecture, $target = $kind
  Push-Location "$root\rust"
  try { Invoke-Tool cargo build --release --workspace --locked --quiet --target $target } finally { Pop-Location }

  $folder = "$work\$architecture"
  New-Item -ItemType Directory $folder | Out-Null
  Copy-Item "$root\rust\target\$target\release\WhatsUsingIt-rust.exe", "$root\rust\target\$target\release\WhatsUsingItMenu.dll" $folder
  Copy-Item "$PSScriptRoot\assets" $folder -Recurse
  $manifest = Get-Content "$PSScriptRoot\AppxManifest.xml" -Raw -Encoding UTF8
  $values = @{ Name = $identity.Name; Publisher = $identity.Publisher; PublisherDisplayName = $identity.PublisherDisplayName; Version = $version; Architecture = $architecture }
  foreach ($key in $values.Keys) { $manifest = $manifest.Replace("{$key}", [Security.SecurityElement]::Escape($values[$key])) }
  [IO.File]::WriteAllText("$folder\AppxManifest.xml", $manifest)

  # The index that lets Windows pick the right size of each picture.
  Invoke-Tool "$tools\makepri.exe" createconfig /cf "$work\priconfig.xml" /dq en-US /o | Out-Null
  # One index for all sizes: by default each size would become its own package.
  $config = [xml](Get-Content "$work\priconfig.xml" -Raw)
  $split = $config.SelectSingleNode('//packaging'); if ($split) { [void]$split.ParentNode.RemoveChild($split) }
  $config.Save("$work\priconfig.xml")
  Invoke-Tool "$tools\makepri.exe" new /pr $folder /cf "$work\priconfig.xml" /mn "$folder\AppxManifest.xml" /of "$folder\resources.pri" /o | Out-Null
  Invoke-Tool "$tools\makeappx.exe" pack /d $folder /p "$work\packages\WhatsUsingIt-$architecture.msix" /o | Out-Null
}
Invoke-Tool "$tools\makeappx.exe" bundle /d "$work\packages" /p "$root\dist\WhatsUsingIt.msixbundle" /bv "$version.0" /o | Out-Null
Get-Item "$root\dist\WhatsUsingIt.msixbundle" | Select-Object FullName, Length
