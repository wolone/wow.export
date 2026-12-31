AUTOMATIC INSTALLATION:
1. Open wow.export
2. From the top-left menu, choose "Install Blender Add-on"
3. Choose "Install Automatically"
4. Restart Blender.
5. Ensure the add-on is enabled in Edit -> Preferences -> Add-ons

MANUAL INSTALLATION:
1. Locate your Blender add-on directory (%AppData%\Blender Foundation\Blender\VERSION\scripts\addons).
2. Copy this io_scene_wowobj directory into that directory.
3. If you are UPDATING the add-on, make sure to delete the __pycache__ directory found inside io_scene_wowobj.
4. Restart Blender.
5. Ensure the add-on is enabled in Edit -> Preferences -> Add-ons

RUST PORTABLE BUILD:
Use the bundled wow-export-blender-addon.zip with Blender Preferences > Add-ons > Install from Disk, then enable the add-on. Restart Blender after updating. Rust terrain layout CSV, nested WMO layouts and liquid JSON are supported; actual Blender runtime testing requires a local Blender installation.

Combined terrain alpha maps: version 0.3.19 groups atlas metadata by chunk and uses global RGBA atlas UVs with chunk-local diffuse/height texture mapping. Both split and combined formats have headless contract tests; actual Blender render testing remains pending.
