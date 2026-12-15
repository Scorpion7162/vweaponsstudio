<img src="assets/icon.svg" width="64" height="64" alt="">

# vWeapons Studio

Create, edit, and export weapon packs for your FiveM server.

## Download

- **Windows** - [Download the latest EXE](https://github.com/Scorpion7162/vweaponsstudio/releases/latest) and open it.
- **Mac** - Open a successful [macOS build](https://github.com/Scorpion7162/vweaponsstudio/actions/workflows/macos.yml) and download the file for Apple Silicon or Intel from **Artifacts**. Unzip it and open **vWeapons Studio**. macOS may ask you to approve opening the app.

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
- **Optimise textures.** Open **Textures** on a model or texture file to work on a single texture. Use **View → Optimise all YTDs** for the whole pack. The app backs up the original files.

## Editing and recovery

- **Ctrl+F** searches IDs, nested metadata, asset names and generated file contents. Use Command on macOS.
- **Ctrl-click** entries to edit matching fields together. The status bar shows the selection count. Editing a field affects the full selection. Single-click an entry to return to individual edits. Rename one entry at a time.
- **Ctrl+Z** and **Ctrl+Y** step through up to 30 metadata revisions for the open project. Use **File → Edit → Compare with saved** to review changes against the last save. With immediate autosave, the saved copy may already match.
- **File → Edit → Restore backup** opens the project's `.backups` folder. Choose a project snapshot to restore. Undo can reverse the restore. History tracks metadata and asset references. Replacing a binary asset or changing its pixels is outside this history. Original textures are kept in `.texture-backups`.
- After an interrupted session, opening the app without a project argument reopens the last project. With delayed autosave, a newer valid checkpoint in `.recovery` restores applied edits. Uncommitted text and unfinished drafts aren't checkpointed. A normal close clears the session marker.
- Use **File → Help → Open diagnostics folder** for the local log and panic backtraces. Review logs for private file paths before sharing.

## Previews and export

Select **3D** beside a legacy YDR. Drag to orbit, right or middle drag to pan, and scroll to zoom. **Expand** opens a larger viewport. F11 toggles fullscreen. **Reset view** restores the camera. Open **Appearance** for lighting, backgrounds and wireframe. **Meshes & materials** contains detail levels and visibility. Select a mesh to see its textures. **Animation** appears on supported GPU models with a skeleton. **Performance** shows the renderer, estimated GPU allocations, memory budget and anti-aliasing controls. **Save PNG** renders a new 3840 × 2160 image on the GPU. Choose an unused filename.

- Cycle through Studio, Daylight and Dark lighting and four background colours. Switch between the lit model, diffuse RGB, diffuse alpha, normal and specular maps. Toggle wireframe, soft shadows and 4× MSAA.
- **LOD** cycles through automatic and available internal detail levels. Automatic selection uses zoom. Open a separate `_hi.ydr` from the assets list to inspect that file. Each mesh lists its shader hash and texture references and can be hidden individually.
- The viewer checks embedded textures, matching dictionaries (including `+hi`), then unique texture names in up to 256 sibling YTD files. Ambiguous or unavailable maps stay unresolved. **Highlight missing** marks affected materials in pink in the lit view.
- The memory control cycles between 128, 256, 512 and 1024 MiB. The displayed estimate covers GPU textures, buffers and render targets. Driver allocations and CPU memory are separate. The renderer drops MSAA when needed. A worker crash or timeout triggers a restart with a simpler 384 × 384 CPU view. Reopen the model to retry the GPU.

Rendering runs in an isolated Rust process. It reads the model’s declared texture dictionary, bump strength, specular intensity, falloff, Fresnel and emissive parameters. Lighting and reflections approximate the game. Enhanced resources and some specialised shaders are unsupported.

On Windows, two optional features use a trusted local `CodeWalker.Core.dll`. Only choose the DLL from your own CodeWalker installation, since Windows loads and executes it.

- For unresolved textures, select **Import GTA textures via CodeWalker**, choose the DLL and your GTA V Legacy installation folder. This builds a local cache in `%LOCALAPPDATA%\vWeaponsStudio\legacy-textures`. It reads Legacy weapons dictionaries and keeps them outside projects and exports. Reimport to refresh the cache.
- On GPU models with a skeleton, use **Open YCD** and select the animation and DLL. The viewer samples compatible bone translation, rotation and scale tracks at 30 Hz and interpolates playback at up to 60 Hz. Use **Clip** to change animations and **Reset** to return to bind pose. This preview supports raw tracks up to 120 seconds within a 120,000-sample budget. It does not reproduce the full game animation graph.


In **Textures**, choose **Preview changes** to compare the original with the current conversion and reduction settings without writing to disk. The estimate measures top-level texture data. Mipmaps, archive compression and padding affect the final file size.

**Export Resource** shows validation, file counts, estimated size and the five most recent export profiles. **Use** loads the profile's destination and inclusion settings into a new export. **Update** uses the current project and options to refresh a managed folder. ZIP files always require a new destination.

Folder exports include `.vws-export.json`. Keep this file for incremental updates. The app checks existing content, stages the new resource beside the destination and reuses unchanged files where hard links are supported. It refuses untracked or externally modified files. Removing a file from the project also removes it from the updated export. Cancel before publication to leave the existing folder intact. If publication fails after moving the previous folder, the app attempts to restore it and reports the backup location if restoration fails.

## Regression checks

Run `cargo test --locked --workspace` for the standard suite. For the full suite, set `VWS_GAME` to the GTA V Legacy directory, `VWS_CODEWALKER` to the trusted DLL and `VWS_CLIP` to a YCD with a root track. The live updater test downloads a GitHub release into a temporary folder. Then use an interactive Windows desktop with a graphics adapter. Set `VWS_TEST_STREAM` to a local Legacy stream directory and `VWS_TEST_MODEL` to a valid YDR. Build with `cargo build --release --locked -p vweapons-app`, set `VWS_TEST_EXE` to the absolute path of the resulting executable, then run `cargo test --release --locked --workspace -- --include-ignored --nocapture`. This includes GPU readback, worker recovery, texture decoding, the native editor smoke test and the 2,000-asset benchmark. The Windows release workflow runs the editor test separately. The smoke test creates an isolated project and drives only its own dialogs. It cancels four pickers, saves a preview PNG, then selects real export destinations, adds a test asset, checks error handling for damaged files and reopens a valid project. Set the environment variable `VWS_DIALOG_CYCLES` to a value from 1 to 30 to repeat the sequence. The Windows workflow runs three cycles.

The editor limits individual in-memory documents such as project JSON, templates and metadata to 256 MiB. This limit does not apply to streaming binary asset copies or the total project size. If metadata is too deeply nested for the project reader, saving stops before the previous manifest or backups are replaced.

## Optional MCP setup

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
