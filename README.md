<img src="assets/icon.svg" width="64" height="64" alt="">

# vWeapons Studio

Create, edit, and export weapon packs for your FiveM server.

Host your exported weapon packs on [Arkser.com](https://arkser.com) and share them through its global CDN.

![Studio with a sample project and the Assets inspector](assets/studio-editor.png)

## Download

Choose a package from [GitHub Releases](https://github.com/Scorpion7162/vweaponsstudio/releases/latest). Earlier releases only have the portable Windows executable.

- **Windows installer** — choose the file ending in `-setup.exe`. Setup installs for your account and offers a desktop shortcut and project file integration. Use Windows Installed apps to uninstall.
- **Windows portable** — open the executable ending in `-windows-x64.exe`. Keep it in a folder where you can write updates.
- **Mac** — open the DMG for your processor, arm64 for Apple Silicon or x86_64 for Intel. Drag Studio into Applications. The builds are ad hoc signed and unnotarized.

## Project shortcuts

Press **Ctrl+K** (Command+K on macOS) and type part of a command. Enter runs the first match. Escape closes the list. Search Settings by subject, such as “backup” or “theme”. Open **Tasks** in the status bar to see outstanding work and cancel supported transfers.

Open a project by dropping its folder, `project.json` or `Studio.vws`. Keep the launcher beside the JSON and assets. It contains no project data. Tabs reopen saved files from disk, so switching clears the undo stack. Named snapshots preserve metadata only. **Compare with file** accepts another project JSON or a snapshot. Editor presets transfer theme, defaults and export switches without paths or MCP settings.

**Resource report** lists asset sizes, missing files, generated manifest target and duplicate IDs across open projects. **Locate missing assets** copies exact filename matches from the chosen folder and skips existing files. Managed folder updates that change the resource keep full copies under `.export-history` in the project. **Roll back export** restores the most recent verified version that differs from the current resource. Failed or unchanged updates leave the previous revision available. If a marked revision is corrupt, rollback stops so you can inspect it before trying an older copy. Each update and rollback consumes disk space. Remove older revision folders manually when no longer needed.

In the GPU viewer, middle-click a surface to inspect its mesh. **Save camera** stores one viewpoint. **Pin comparison** keeps a still frame beside the live view. For a cutout, select **Appearance → Background → Transparent** before **Save PNG**. The transparent export disables multisampling.

**Share crash report** in the command palette saves a redacted JSON file after a panic in the current build. It contains only the app version, OS family, architecture and source line. No uploads happen automatically. If an administrator sets `VWS_CRASH_ENDPOINT` to an HTTPS URL, the command offers a one-time upload with the destination and full payload displayed before consent. The receiving server can see the IP address.

## Packaging

Build the release executable, then run `./scripts/package.ps1 -Version 0.2.2` with the actual workspace version and Inno Setup 6 installed. Use `-Compiler` for a custom ISCC location. Run `./scripts/test-install.ps1 -WithBaseline` to install a hash-verified v0.2.2 payload into an isolated directory, upgrade it to the local build and test removal. The test verifies shortcut targets and project commands in a temporary folder and a temporary per-user registry key. Tagged builds can use the GitHub secrets `VWS_PFX` (base64 PFX) and `VWS_PASSWORD` to sign the Windows executable and setup. Without them, both files are unsigned. Scheduled Windows builds are available as Actions artifacts. The updater only follows stable releases. Set the repository variable `VWS_REQUIRE_SIGNING=true` to block a tagged Windows release when the signing certificate is unavailable. The packaging script verifies the signer and timestamp. macOS CI mounts the finished DMG, checks the signature and version, and verifies window startup with an isolated profile on Intel and Apple Silicon.

## Updates

Windows x64 builds check GitHub’s latest stable release in the background at startup. **Help → Check for updates** retries manually. When a newer version is available, **Update now** downloads the executable beside the current copy, verifies the GitHub SHA-256 digest and restarts Studio. Finish any active draft first. If the replacement fails its Windows startup check, the helper restores the previous executable. A successful update keeps a backup in the adjacent `.vws-update-*` directory. The installation folder must be writable. Other platforms open the releases page for manual updates.

Maintainers can run `./scripts/version.ps1` to display the workspace version or pass `patch`, `minor` or `major` to bump it. Use `-WhatIf` to preview. Publishing is separate and requires a matching Git tag.

## Make your first weapon pack

1. Choose **New weapon pack**. Give it a name and pick where to save it.
2. Click **Add Weapon**. Pick a class, then a base weapon to load its starting values. For a Pistol .50, choose **Pistol** and **Pistol .50**. For a ball you can throw, choose **Throwable** and **Ball**. For a baseball bat, choose **Melee** and **Baseball Bat**.
3. Enter a unique game ID, such as `WEAPON_MYBALL`. Add your model file and its texture file if it has one, then click **Add Weapon** again.
4. Select your new weapon on the left. It already has starting values based on your choice. Use **Sound set** to choose a sound by name.
5. Click **Export Resource** and choose **Export folder** or **Export ZIP**. Open the included **INSTALL.md** for the exact steps to install the pack on your server. If you use ox_inventory, select **Include ox_inventory setup** before exporting.

To edit a pack you already have, choose **Import existing resource** and select its folder. To return to a saved project, select it under **Recent Projects** or choose **Open project**.

## Useful tools

- **Organise a pack.** Right-click a class or group to make a folder, then drag weapons into it. Right-click a weapon to change its class.
- **Check before exporting.** Choose **View → Validate project** to look for issues such as missing textures.
- **Optimise textures.** Open **Textures** on a model or texture file to work on a single texture. Click **Optimise pack** next to **View** on the main toolbar or in the texture inspector, then **Optimise all** to process YTDs and embedded YDR textures. The checked 1K preset caps main textures at 1024 × 1024 and specular and normal maps at 128 × 128. Pick 512 or 2K, or adjust the three sliders independently. Sizes halve until they fit, preserving proportions without upscaling. Names such as `_s` and `_spec` identify specular maps, while `_n`, `_normal` and `_bump` identify normals. Other names use the main limit. Pack optimisation uses DXT5 for main textures and DXT1 (without alpha) for specular and normal maps. It automatically fills missing mip levels down to the last complete 4 × 4 block. The app keeps the original files in `.texture-backups`.

## Editing and recovery

- **Ctrl+F** searches IDs, nested metadata, asset names and generated file contents. Use Command on macOS.
- **Ctrl-click** entries to edit matching fields together. The status bar shows the selection count. Editing a field affects the full selection. Single-click an entry to return to individual edits. Rename one entry at a time.
- **Ctrl+Z** and **Ctrl+Y** step through up to 30 metadata revisions for the open project. Use **File → Edit → Compare with saved** to review changes against the last save. With immediate autosave, the saved copy may already match.
- **File → Edit → Restore backup** opens the project's `.backups` folder. Choose a project snapshot to restore. Undo can reverse the restore. History tracks metadata and asset references. Replacing a binary asset or changing its pixels is outside this history. Original textures are kept in `.texture-backups`.
- Studio checks the contents of `project.json` before saving, even if its size and modification time are unchanged. When Studio detects an external edit, it saves the local metadata in a separate `.backups/conflict-*.json` file. Reopen the project, compare that snapshot with the external changes, and use **Restore backup** if you want the local version.
- After an interrupted session, opening the app without a project argument reopens the last project. With delayed autosave, a newer valid checkpoint in `.recovery` offers a choice to restore applied edits or keep the saved version. Uncommitted text and unfinished drafts aren't checkpointed. A normal close clears the session marker.
- Use **File → Help → Open diagnostics folder** for the local log and panic backtraces. Review logs for private file paths before sharing.

## Previews and export

Select **3D** beside a legacy YDR. Drag to orbit, right drag to pan, middle-click to select a mesh, and scroll to zoom. **Expand** opens a larger viewport. F11 toggles fullscreen. **Reset view** restores the camera. Open **Appearance** for lighting, backgrounds and wireframe. **Meshes & materials** contains detail levels and visibility. Select a mesh to see its textures. **Animation** appears on supported GPU models with a skeleton. **Performance** shows the renderer, estimated GPU allocations, memory budget and anti-aliasing controls. **Save PNG** renders a new 3840 × 2160 image on the GPU. Choose an unused filename.

- Cycle through Studio, Daylight and Dark lighting and adjust light direction and intensity. Choose one of four background colours or a transparent background. Inspect RGB, alpha, normal and specular maps, surface normals, UV checker, direct and indirect lighting. Toggle wireframe, soft shadows and 4× MSAA.
- **Appearance → Load HDR panorama** accepts a 2:1 Radiance `.hdr` image up to 4096 × 2048 and 64 MiB. Studio projects the image onto nine spherical harmonics for diffuse lighting and soft reflections. Small, bright details blur. Use **Clear HDR lighting** to return to the preset. The panorama affects the current preview and PNG export. It is not saved in the project.
- **Save PNG** streams 15 horizontal strips to a temporary file and publishes the result only after encoding succeeds. The camera framing and shadows use full-image coordinates. An interrupted export leaves the destination untouched.
- **LOD** cycles through automatic and available internal detail levels. Automatic selection uses zoom. Open a separate `_hi.ydr` from the assets list to inspect that file. Each mesh lists its shader hash and texture references and can be hidden individually.
- The viewer checks embedded textures, matching dictionaries (including `+hi`), then unique texture names in up to 256 sibling YTD files. Ambiguous or unavailable maps stay unresolved. **Highlight missing** marks affected materials in pink in the lit view.
- The memory control cycles between 128, 256, 512 and 1024 MiB. The displayed estimate covers GPU textures, buffers and render targets. Driver allocations and CPU memory are separate. The renderer drops MSAA when needed. At 128 MiB the viewer requests maps up to 2048 pixels per side. Higher budgets allow up to 4096. Zoom and PNG export use the same texture limit. Studio prefers authored mipmaps where available. Wireframe indices are allocated only in wireframe mode. A worker crash or timeout triggers a restart with a simpler 384 × 384 CPU view. Reopen the model to retry the GPU.

Rendering runs in an isolated Rust process. It reads the model’s declared texture dictionary, bump strength, specular intensity, falloff, Fresnel and emissive parameters. Lighting and reflections approximate the game. Enhanced resources and some specialised shaders are unsupported.

On Windows, two optional features use a trusted local `CodeWalker.Core.dll`. Only choose the DLL from your own CodeWalker installation, since Windows loads and executes it.

- For unresolved textures, select **Import GTA textures via CodeWalker**, choose the DLL and your GTA V Legacy installation folder. This builds a local cache in `%LOCALAPPDATA%\vWeaponsStudio\legacy-textures`. It reads Legacy weapons dictionaries and keeps them outside projects and exports. Reimport to refresh the cache. Studio keeps the existing library if the import finds no readable textures.
- On GPU models with a skeleton, use **Open YCD** and select the animation and DLL. The viewer samples compatible bone translation, rotation and scale tracks at 30 Hz and interpolates playback at up to 60 Hz. Use **Clip** to change animations and **Reset** to return to bind pose. This preview supports raw tracks up to 120 seconds within a 120,000-sample budget. It does not reproduce the full game animation graph.


In **Textures**, choose **Preview changes** to compare an individual texture with the original before writing it to disk. The preview has its own controls, independent of batch settings. The estimate measures top-level texture data. Mipmaps, archive compression and padding affect the final file size.

**Export Resource** shows validation, file counts, estimated size and the five most recent export profiles. **Use** loads the profile's destination and inclusion settings into a new export. **Update** uses the current project and options to refresh a managed folder. ZIP files always require a new destination. Use a folder for packs with an individual file of 4 GiB or more.

Folder exports include `.vws-export.json`. Keep this file for incremental updates. The app checks existing content, stages the new resource beside the destination and reuses unchanged files where hard links are supported. It refuses untracked files, unexpected directories and externally modified files. Removing a file from the project also removes it from the updated export. Cancel before publication to leave the existing folder intact. If publication fails after moving the previous folder, the app attempts to restore it and reports the backup location if restoration fails.

## Regression checks

Run `cargo test --locked --workspace` for the standard suite. For the full suite, set `VWS_GAME` to the GTA V Legacy directory, `VWS_CODEWALKER` to the trusted DLL and `VWS_CLIP` to a YCD with a root track. The live updater test downloads a GitHub release into a temporary folder. Then use an interactive Windows desktop with a graphics adapter. Set `VWS_TEST_STREAM` to a local Legacy stream directory and `VWS_TEST_MODEL` to a valid YDR. Build with `cargo build --release --locked -p vweapons-app`, set `VWS_TEST_EXE` to the absolute path of the resulting executable, then run `cargo test --release --locked --workspace -- --include-ignored --nocapture`. This includes GPU readback, worker recovery, texture decoding, the native editor smoke test and the 2,000-asset benchmark. The Windows release workflow runs the editor test separately. The smoke test creates an isolated project and drives only its own dialogs. It cancels four pickers, saves a preview PNG, then selects real export destinations, adds a test asset, checks error handling for damaged files and reopens a valid project. Set the environment variable `VWS_DIALOG_CYCLES` to a value from 1 to 30 to repeat the sequence. The Windows workflow runs three cycles.

The editor limits individual in-memory documents such as project JSON, templates and metadata to 256 MiB. This limit does not apply to streaming binary asset copies or the total project size. If metadata is too deeply nested for the project reader, saving stops before the previous manifest or backups are replaced.

## Optional MCP setup

The editor and MCP file previews include the default manifest, metadata and client script when applicable. Export adds the destination-specific `INSTALL.md`, copies streaming assets and applies the selected inventory and spawn-name options. MCP reads the last saved project on disk.

If your AI tool supports MCP, add this to its MCP settings. Replace the example path with the location of your Windows EXE.

```json
{
  "mcpServers": {
    "vweapons-studio": {
      "command": "C:/path/to/vweapons-studio.exe",
      "args": ["--mcp"]
    }
  }
}
```

Restart your AI tool and give it the folder of a saved vWeapons Studio project. It can read the project and preview the files the app would export.

### Google Drive for desktop on Windows

If Windows says the path contains an untrusted mount point, change Google Drive for desktop's streaming location from **Folder** to **Drive letter**, or switch My Drive to **Mirror files** and select the mirrored local folder. Studio uses the Windows file picker and needs a path Windows can traverse. You can also drag an accessible resource folder, project folder, or replacement metadata file from Explorer onto Studio.
