<img src="assets/icon.svg" width="64" height="64" alt="">

# vWeapons Studio

Create, edit, and export weapon packs for your FiveM server.

## Download

- **Windows** - [Download the latest EXE](https://github.com/Scorpion7162/vweaponsstudio/releases/latest) and open it.
- **Mac** - Open a successful [macOS build](https://github.com/Scorpion7162/vweaponsstudio/actions/workflows/macos.yml) and download the file for Apple Silicon or Intel from **Artifacts**. Unzip it and open **vWeapons Studio**. macOS may ask you to approve opening the app.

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
