"""Check the file contract consumed by the WoWOBJ add-on, without importing bpy.

Run after the Rust map smoke test:
  python -B addons/blender/tests/check_export_contract.py path/to/adt_2_3.obj
"""
from importlib.util import spec_from_file_location, module_from_spec
from pathlib import Path
import csv
import json
import math
import sys

spec = spec_from_file_location("rust_compat", Path(__file__).resolve().parents[1] / "io_scene_wowobj/rust_compat.py")
compat = module_from_spec(spec)
spec.loader.exec_module(compat)

ADT_FIELDS = "ModelFile;PositionX;PositionY;PositionZ;RotationX;RotationY;RotationZ;RotationW;ScaleFactor;ModelId;Type;FileDataID;DoodadSetIndexes;DoodadSetNames".split(";")
WMO_FIELDS = "ModelFile;PositionX;PositionY;PositionZ;RotationW;RotationX;RotationY;RotationZ;ScaleFactor;DoodadSet;FileDataID".split(";")


def check_scene(root_obj):
    root_obj = root_obj.resolve()
    base = root_obj.parent
    seen = set()
    scoped = set()
    rows = 0

    def check_obj(path):
        nonlocal rows
        path = path.resolve()
        assert path.is_relative_to(base), f"model escapes scene: {path}"
        if path in seen:
            return
        seen.add(path)
        content = path.read_text("utf-8").splitlines()
        assert content[0].encode() == compat.RUST_OBJ_HEADER
        vertices = sum(line.startswith("v ") for line in content)
        assert vertices == sum(line.startswith("vn ") for line in content)
        assert vertices == sum(line.startswith("vt ") for line in content)
        mtl = next(line.split()[1] for line in content if line.startswith("mtllib "))
        materials = set()
        for line in (path.parent / mtl).read_text("utf-8").splitlines():
            if line.startswith("newmtl "):
                raw_name = line.split()[1]
                materials.add(raw_name)
                name = compat.scoped_material(path, raw_name)
                assert name not in scoped
                scoped.add(name)
            elif line.startswith("map_Kd "):
                texture = path.parent / line.split()[1]
                assert texture.is_file(), f"missing texture: {texture}"
                metadata = texture.with_suffix(".json")
                if metadata.is_file():
                    layer_data = json.loads(metadata.read_text("utf-8"))
                    if "layers" in layer_data:
                        groups = compat.combined_layers_by_chunk(layer_data["layers"])
                        if groups:
                            group_ids = {compat.terrain_chunk_index(line.split()[1]) for line in content if line.startswith("g ")}
                            assert groups.keys() <= group_ids
                            assert sum(map(len, groups.values())) == len(layer_data["layers"])
                            if "vertexColors" in layer_data:
                                for chunk in layer_data["vertexColors"]:
                                    assert chunk["chunkIndex"] in groups
                                    assert len(chunk["shading"]) == 145
                        else:
                            groups = {None: layer_data["layers"]}
                            if "vertexColors" in layer_data:
                                assert len(layer_data["vertexColors"]) == 145
                        for chunk_index, layers in groups.items():
                            for index, layer in enumerate(layers):
                                assert layer["index"] == index
                                assert layer["imageIndex"] == max(0, index - 1) // 4
                                assert layer["channelIndex"] == (-1 if index == 0 else (index - 1) % 4)
                                assert (path.parent / layer["file"]).is_file()
                                if "heightFile" in layer:
                                    assert (path.parent / layer["heightFile"]).is_file()
                                if layer["imageIndex"]:
                                    extra = texture.with_name(f"{texture.stem}_{layer['imageIndex']}{texture.suffix}")
                                    assert extra.is_file()
                                if chunk_index is not None:
                                    repeat, (u, v) = compat.terrain_texture_transform(layer["scale"], chunk_index)
                                    row, col = divmod(chunk_index, 16)
                                    assert math.isclose(col / 16 * repeat + u, 0, abs_tol=1e-6)
                                    assert math.isclose((15-row) / 16 * repeat + v, 0, abs_tol=1e-6)
        group = False
        for line in content:
            if line.startswith("g "):
                group = True
            elif line.startswith("usemtl "):
                assert line.split()[1] in materials
            elif line.startswith("f "):
                assert group
                corners = line.split()[1:]
                assert len(corners) == 3
                for corner in corners:
                    v, uv, normal = map(int, corner.split("/"))
                    assert 1 <= v == uv == normal <= vertices
        csv_path = path.with_name(path.stem + "_ModelPlacementInformation.csv")
        if csv_path.is_file():
            with csv_path.open(encoding="utf-8", newline="") as stream:
                reader = csv.DictReader(stream, delimiter=";")
                assert reader.fieldnames in (ADT_FIELDS, WMO_FIELDS)
                for row in reader:
                    rows += 1
                    for key in ("PositionX", "PositionY", "PositionZ",
                                "RotationX", "RotationY", "RotationZ", "ScaleFactor"):
                        assert math.isfinite(float(row[key]))
                    if row["RotationW"]:
                        assert math.isfinite(float(row["RotationW"]))
                    check_obj(path.parent / row["ModelFile"])

    check_obj(root_obj)
    liquid = Path(compat.liquid_path(root_obj))
    if root_obj.name.startswith("adt_"):
        data = json.loads(liquid.read_text("utf-8"))
        assert len(data["liquidChunks"]) == 256
        for chunk in data["liquidChunks"]:
            for instance in chunk.get("instances", []):
                assert len(instance["worldPosition"]) == 3
                assert len(instance["vertexData"]["height"]) == (instance["width"] + 1) * (instance["height"] + 1)
    print(f"Blender file contract PASS: {len(seen)} OBJ files, {rows} placement rows, {len(scoped)} scoped materials, liquid path {liquid.name}")


if __name__ == "__main__":
    check_scene(Path(sys.argv[1]))