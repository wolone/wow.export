"""Headless checks of Rust add-on compatibility helpers; no Blender required."""
from importlib.util import spec_from_file_location, module_from_spec
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
import ast

ROOT = Path(__file__).resolve().parents[1] / "io_scene_wowobj"
spec = spec_from_file_location("rust_compat", ROOT / "rust_compat.py")
compat = module_from_spec(spec)
spec.loader.exec_module(compat)


class CompatibilityTests(unittest.TestCase):
    def test_per_path_material_and_texture_names(self):
        self.assertNotEqual(compat.scoped_material("a/file.obj", "material_0"),
                            compat.scoped_material("b/file.obj", "material_0"))
        self.assertNotEqual(compat.scoped_image("a/texture_44.png"),
                            compat.scoped_image("b/texture_44.png"))
        self.assertEqual(compat.scoped_material("a/file.obj", "material_0"),
                         compat.scoped_material("a/./file.obj", "material_0"))

    def test_liquid_original_name_and_rust_legacy_fallback(self):
        with TemporaryDirectory() as folder:
            obj = Path(folder) / "adt_2_3.obj"
            canonical = Path(folder) / "liquid_2_3.json"
            legacy = Path(folder) / "adt_2_3_LiquidInformation.json"
            self.assertEqual(Path(compat.liquid_path(obj)), canonical)
            legacy.touch()
            self.assertEqual(Path(compat.liquid_path(obj)), legacy)
            canonical.touch()
            self.assertEqual(Path(compat.liquid_path(obj)), canonical)

    def test_plugin_python_syntax(self):
        for path in ROOT.glob("*.py"):
            ast.parse(path.read_text(encoding="utf-8"), filename=str(path))


if __name__ == "__main__":
    unittest.main()