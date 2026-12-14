"""Compare two static glTF exports using Blender's importer."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import sys

import bpy

AXES = 3
DIGEST_MODULUS = 1 << 128


def read_model(path: Path, tolerance: float) -> dict:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if bpy.ops.import_scene.gltf(filepath=str(path)) != {"FINISHED"}:
        raise ValueError(f"Could not import {path.name}")

    low, high = [math.inf] * AXES, [-math.inf] * AXES
    mesh_count = triangle_count = signed_digest = 0
    materials = set()
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH":
            continue
        mesh = obj.data
        mesh.calc_loop_triangles()
        if not mesh.loop_triangles:
            continue
        mesh_count += 1
        mesh_materials = mesh.materials
        matrix = obj.matrix_world.copy()
        for tri in mesh.loop_triangles:
            material = mesh_materials[tri.material_index] if tri.material_index < len(mesh_materials) else None
            if material:
                materials.add(material)
            triangle_count += 1
            corners = []
            for index in tri.vertices:
                world = matrix @ mesh.vertices[index].co
                position = tuple(float(world[axis]) for axis in range(AXES))
                if not all(math.isfinite(value) for value in position):
                    raise ValueError(f"Non-finite vertex in {path.name}")
                for axis, value in enumerate(position):
                    low[axis] = min(low[axis], value)
                    high[axis] = max(high[axis], value)
                corners.append(tuple(round(value / tolerance) for value in position))
            # Canonicalize the starting vertex, without ignoring winding or world orientation.
            canonical = min(tuple(corners[k:] + corners[:k]) for k in range(3))
            digest = hashlib.blake2b(repr(canonical).encode("ascii"), digest_size=16).digest()
            signed_digest = (signed_digest + int.from_bytes(digest, "big")) % DIGEST_MODULUS

    if not triangle_count:
        raise ValueError(f"No mesh triangles in {path.name}")

    images = set()
    for material in materials:
        if material.use_nodes:
            images.update(node.image for node in material.node_tree.nodes
                          if node.type == "TEX_IMAGE" and node.image is not None)
    textures = sorted(
        ({"name": image.name, "width": image.size[0], "height": image.size[1],
          "embedded": bool(image.packed_file), "loaded": bool(image.has_data)}
         for image in images),
        key=lambda image: image["name"],
    )
    return {
        "file": path.name,
        "mesh_objects": mesh_count,
        "triangles": triangle_count,
        "bounds_min_xyz": low,
        "bounds_max_xyz": high,
        "materials": sorted(material.name for material in materials),
        "textures": textures,
        "world_triangles_with_winding": f"{signed_digest:032x}",
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("legacy", type=Path)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("--tolerance", type=float, default=1e-5, help="World-space bounds tolerance and digest grid.")
    parser.add_argument("--report", type=Path, help="Write a JSON report. An existing file is never replaced.")
    parser.add_argument("--strict-geometry", action="store_true", help="Exit unsuccessfully on geometry differences.")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
    if not math.isfinite(args.tolerance) or not 1e-12 <= args.tolerance <= 1:
        parser.error("--tolerance must be between 1e-12 and 1")

    old = read_model(args.legacy.resolve(strict=True), args.tolerance)
    new = read_model(args.desktop.resolve(strict=True), args.tolerance)
    bounds_delta = max(
        abs(a - b) for key in ("bounds_min_xyz", "bounds_max_xyz")
        for a, b in zip(old[key], new[key])
    )
    checks = {
        "same_triangle_count": old["triangles"] == new["triangles"],
        "bounds_within_tolerance": bounds_delta <= args.tolerance,
        "same_quantized_world_triangles_and_winding": (
            old["world_triangles_with_winding"] == new["world_triangles_with_winding"]
        ),
    }
    result = {
        "legacy": old,
        "desktop": new,
        "tolerance": args.tolerance,
        "max_bounds_delta": bounds_delta,
        "geometry_checks": checks,
    }
    report = json.dumps(result, ensure_ascii=False, indent=2)
    print(report, flush=True)
    if args.report is not None:
        with args.report.open("x", encoding="utf-8") as output:
            output.write(report + "\n")
    if args.strict_geometry and not all(checks.values()):
        raise ValueError("Geometry comparison failed; review the report and confirm matching geosets and poses.")


if __name__ == "__main__":
    main()
