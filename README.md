<img src="assets/icon.svg" width="64" height="64" alt="">

# vWeaponsStudio

Created in [T3 Code](https://t3.codes).

## Phase 1 foundation

The Rust 2024 workspace contains `crates/core` for persistence, metadata import and compilation, and `crates/app` for the future editor. The app manifest pins GPUI as an optional dependency. The core stores editable XML nodes with ordered children and attributes so imported fields can survive a project round trip.

## Reference schema

The [reference exporter](https://github.com/Mushurelie/vWeaponsToolkit-v2/blob/a3d593c60bc992c652ff45b4d9a3b6f3d6d22284/src/export/cWeaponExporter.cpp) ships the same four metadata files for every base weapon template. Component templates live in a separate directory.

| File | XML root and principal blocks | Manifest type |
| --- | --- | --- |
| weapons.meta | CWeaponInfoBlob / SlotNavigateOrder, Infos, Ammos | WEAPONINFO_FILE |
| weaponarchetypes.meta | CWeaponModelInfo__InitDataList / InitDatas / Item | WEAPON_METADATA_FILE |
| weaponanimations.meta | CWeaponAnimationsSets / WeaponAnimationsSets / Item / WeaponAnimations | WEAPON_ANIMATIONS_FILE |
| pedpersonality.meta | CPedModelInfo__PersonalityDataList / MovementModeUnholsterData, MovementModes | PED_PERSONALITY_FILE |
| weaponcomponents.meta | CWeaponComponentInfoBlob / Infos / Item | WEAPONCOMPONENTSINFO_FILE |

Weapon substitutions cover Name, Slot, Model, Audio, DamageType and HumanNameHash as text. Damage, HeadShotDamageModifierPlayer, AnimReloadRate and WeaponRange use value attributes. AmmoInfo uses ref or value on weapon entries. Animation entries use the weapon identifier and AnimFireRateModifier. Archetypes include modelName, txdName, ptfxAssetName and lodDist, and personality entries refer to the weapon identifier.

The component exporter replaces Name and Model. When the clip override is positive it writes ClipSize as a value attribute and AmmoInfo as text. Tracer, FMJ, Incendiary and Explosive require the appropriate game ammo references and definitions. The reference writer does not emit four dedicated flag fields. The weapon stores each component under AttachPoints / Item / Components / Item with its Name and Default value. AttachBone comes from the template's WeaponAttachBone and defaults to WAPAttach when absent. The supplied templates use WAPClip for clips, WAPScop and WAPScop_2 for scopes, WAPFlshLasr for lights, WAPSupp for suppressors and WAPGrip for grips.

The reference writes recursive wildcard manifest entries for a single generated weapon. The core instead merges lists within each metadata root, combines keyed animation sets, normalizes weapon slots and writes explicit data_file paths under meta/ for the resulting files.

### Base template inventory

- `WEAPON_ADVANCEDRIFLE`
- `WEAPON_APPISTOL`
- `WEAPON_ASSAULTRIFLE`
- `WEAPON_ASSAULTSHOTGUN`
- `WEAPON_ASSAULTSMG`
- `WEAPON_BALL`
- `WEAPON_BAT`
- `WEAPON_CARBINERIFLE`
- `WEAPON_COMBATMG`
- `WEAPON_COMBATPISTOL`
- `WEAPON_CROWBAR`
- `WEAPON_GOLFCLUB`
- `WEAPON_GRENADELAUNCHER`
- `WEAPON_HAMMER`
- `WEAPON_HATCHET`
- `WEAPON_HEAVYPISTOL`
- `WEAPON_HEAVYSNIPER`
- `WEAPON_KNIFE`
- `WEAPON_MACHETE`
- `WEAPON_MARKSMANRIFLE`
- `WEAPON_MG`
- `WEAPON_MICROSMG`
- `WEAPON_MINISMG`
- `WEAPON_NIGHTSTICK`
- `WEAPON_PISTOL`
- `WEAPON_PISTOL50`
- `WEAPON_PUMPSHOTGUN`
- `WEAPON_REVOLVER`
- `WEAPON_SAWNOFFSHOTGUN`
- `WEAPON_SMG`
- `WEAPON_SNIPERRIFLE`
- `WEAPON_SNSPISTOL`
- `WEAPON_SPECIALCARBINE`
- `WEAPON_STUNGUN`

## Run the desktop editor

Run `cargo run -p vweapons-app` from the workspace root for local development.

To share the Windows application, run `cargo build --release -p vweapons-app` and distribute `target/release/vweapons-studio.exe`. The release build embeds the Direct3D shaders. The debug executable uses shader files from the Cargo checkout on the build machine.

- **Import resource** opens a FiveM resource folder with a supported `fxmanifest.lua`. **Import replacement** opens a loose weapon `.meta` and copies adjacent `.ydr` and `.ytd` files into a new project.
- In **First-person aim**, select a value to edit. Use **Ctrl+A** to clear the value, **Enter** to apply and save, or **Esc** to cancel. Per-scope fields include the component identifier in their label.
- **Export folder** or **Export ZIP** writes the resource with an explicit `fxmanifest.lua`, generated metadata, and streaming assets.

### Fullscreen, nested imports, and asset inspection

Use **Fullscreen** or **F11** to toggle fullscreen. In **Import → FiveM resource folder**, you can choose a parent folder and select from the resources found below it. Imports with conflicting metadata merge keys retain separate generated metadata files in manifest order. The exporter handles weapon metadata and streaming assets. Resource scripts and external dependencies require separate handling.

**Models & textures** opens the project's asset folder. On Windows, **Open CodeWalker…** starts the installed CodeWalker RPF Explorer and opens the asset folder so you can locate the project's YDR and YTD files. [CodeWalker RPF Explorer](https://github.com/dexyfex/CodeWalker#rpf-explorer)

### MCP

Build the shareable desktop executable with `cargo build --release -p vweapons-app`. Register it as a stdio MCP server with the argument `--mcp`. For a client that uses JSON configuration, enter the absolute executable path.

```json
{
  "mcpServers": {
    "vweapons-studio": {
      "command": "C:/absolute/path/to/vweapons-studio.exe",
      "args": ["--mcp"]
    }
  }
}
```

`inspect_project` takes a saved project folder and returns entries, assets, and diagnostics. `preview_file` takes the folder and a generated resource path such as `fxmanifest.lua`. Both tools read saved projects from disk.

### Benchmark a large resource

Set `VWEAPONS_RESOURCE_TEST` to the resource folder and run `cargo test -p vweapons-core imports_external_nested_resource -- --nocapture`. The test times import, 12 changed autosaves with five retained backups, export, and reimport separately. It checks that the exported pack can be reopened with the same weapon, component, and asset entries.

## Windows builds and versioning

GitHub Actions tests and builds the Windows x64 application for pushes to
`master`, pull requests, and manual runs. Download the executable and SHA-256
checksum from the run's **Artifacts** section. Version tags such as `v0.1.0`
also publish those files to GitHub Releases.

The workspace uses [Semantic Versioning](https://semver.org/). When app source,
assets, or Cargo files change on `master`, the version workflow increments the
patch version in Cargo.toml and Cargo.lock, commits and tags it, and starts the
tagged Windows and macOS builds. The Windows workflow publishes the tagged
release. macOS ZIPs are available as artifacts from the tagged macOS run.
Docs-only changes do not bump the version. The app shows its version in
**Help**, in Windows executable metadata, and with `--version`.

## macOS builds

The macOS workflow builds native Apple Silicon (`arm64`) and Intel (`x86_64`)
ZIPs. Download the matching artifact from GitHub Actions, unzip it, and open
`vWeapons Studio.app`. The bundles are ad hoc signed and are not Apple-notarized.
Use Command for editor shortcuts. Project recents and settings live in
`~/Library/Application Support/vWeaponsStudio/`. Asset reveal opens Finder.
CodeWalker integration is available in the Windows build.

To build locally on macOS, install Rust and Xcode with its Metal toolchain, then
run `cargo build --locked --release -p vweapons-app`.
