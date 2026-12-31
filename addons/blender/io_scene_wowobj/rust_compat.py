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

def terrain_chunk_index(name):
    """Resolve Rust chunk_row_col and original numeric OBJ group names."""
    try:
        if name.startswith("chunk_"):
            _, row, col = name.split("_")
            row, col = int(row), int(col)
            if 0 <= row < 16 and 0 <= col < 16:
                return row * 16 + col
        else:
            index = int(name)
            if 0 <= index < 256:
                return index
    except ValueError:
        pass
    return None


def combined_layers_by_chunk(layers):
    groups = {}
    for layer in layers:
        if not isinstance(layer, dict) or type(layer.get("index")) is not int:
            continue
        index = layer.get("chunkIndex")
        if type(index) is int and 0 <= index < 256:
            groups.setdefault(index, []).append(layer)
    for index in list(groups):
        groups[index].sort(key=lambda layer: layer["index"])
        if [layer["index"] for layer in groups[index]] != list(range(len(groups[index]))):
            del groups[index]
    return groups


def terrain_texture_transform(scale, chunk_index=None):
    """Map global atlas UV to the original chunk-local diffuse/height repeat."""
    repeat = 8 / scale
    if chunk_index is None:
        return repeat, (0, 0)
    row, col = divmod(chunk_index, 16)
    return 16 * repeat, (-col * repeat, -(15 - row) * repeat)