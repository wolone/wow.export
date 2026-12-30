"""Compatibility helpers for the Rust OBJ/MTL and terrain sidecar format."""
import hashlib
import os

RUST_OBJ_HEADER = b"# Exported using wow.export (Rust)"


def path_key(path):
    return hashlib.sha256(os.path.normcase(os.path.abspath(path)).encode("utf-8")).hexdigest()[:12]


def scoped_material(object_path, name):
    return f"rust_{path_key(object_path)}_{name}"


def scoped_image(texture_path):
    # Two assets can refer to different PNG contents at the same basename.
    name = os.path.splitext(os.path.basename(texture_path))[0]
    return f"{name}_{path_key(texture_path)}"


def liquid_path(object_path):
    base, _ = os.path.splitext(object_path)
    stem = os.path.basename(base)
    tile = stem[4:] if stem.startswith("adt_") else stem
    original = os.path.join(os.path.dirname(base), f"liquid_{tile}.json")
    if os.path.isfile(original):
        return original
    legacy = base + "_LiquidInformation.json"
    return legacy if os.path.isfile(legacy) else original