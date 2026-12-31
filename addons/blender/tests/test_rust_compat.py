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

    def test_combined_atlas_group_and_local_uv(self):
        self.assertEqual(compat.terrain_chunk_index("chunk_2_3"), 35)
        self.assertEqual(compat.terrain_chunk_index("35"), 35)
        self.assertIsNone(compat.terrain_chunk_index("chunk_16_0"))
        self.assertIsNone(compat.terrain_chunk_index("256"))
        layers = [{"chunkIndex":1,"index":1},{"chunkIndex":0,"index":0},
                  {"chunkIndex":1,"index":0},{"chunkIndex":2,"index":3}]
        groups = compat.combined_layers_by_chunk(layers)
        self.assertEqual(sorted(groups), [0, 1])
        self.assertEqual([layer["index"] for layer in groups[1]], [0, 1])
        repeat, (u_offset, v_offset) = compat.terrain_texture_transform(16, 35)
        self.assertEqual(repeat, 8)
        self.assertEqual((u_offset, v_offset), (-1.5, -6.5))
        self.assertAlmostEqual(3/16 * repeat + u_offset, 0)
        self.assertAlmostEqual(13/16 * repeat + v_offset, 0)
        self.assertAlmostEqual(4/16 * repeat + u_offset, 0.5)
        self.assertEqual(compat.terrain_texture_transform(4), (2, (0, 0)))

    def test_plugin_python_syntax(self):
        for path in ROOT.glob("*.py"):
            ast.parse(path.read_text(encoding="utf-8"), filename=str(path))


if __name__ == "__main__":
    unittest.main()