"""Builds the model fixtures in Blender and exports them as FBX.

    blender --background --factory-startup --python-exit-code 1 \
        --python tests/fixtures/rigged_watch.py -- tests/fixtures

writes, into the folder after `--`:

- `rigged_watch.fbx`: a watch built as the game's `watch.rbxm` is, from boxes and
  cylinders. An armature with the bones WristDevice, WristDial (under
  WristDevice) and WristDialRing (under WristDial) holds the three meshes of
  those names, each parented to its bone; the other nine meshes are parented
  to one of those three; the empties LeftWristRigAttachment and
  WristDialFaceAttachment are parented to WristDevice and WristDial. Custom
  properties sit on the armature, two bones, two meshes and an empty: the
  armature's Roblox part properties (`CanCollide` and the rest) are every
  part's, as the game's watch has them, and the glows are `Neon`.
  WristDialRing is posed 30 degrees about its X, and the armature is exported
  at rest (`pose_position` `REST`), as a model must be.
- `rigged_watch_posed.fbx`: the same exported in its pose, which a file with no
  BindPose can't tell from a rest.
- `unrigged.fbx`: three loose meshes, one turned and one scaled.
- `rigged_watch.expected.json` and `unrigged.expected.json`: what the script
  set, read back from Blender after the scene updated: each object's and
  bone's world matrix, each mesh's bounds in its own space, its scale, its
  colour and its counts, and the custom properties.

Nothing is saved but those files.
"""

import json
import math
import os
import sys

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

OUT = sys.argv[sys.argv.index("--") + 1]


def linear(srgb):
    """The linear value Blender stores for an sRGB colour channel."""
    if srgb <= 0.04045:
        return srgb / 12.92
    return ((srgb + 0.055) / 1.055) ** 2.4


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def material(name, srgb):
    mat = bpy.data.materials.new(name)
    rgba = (*[linear(c) for c in srgb], 1.0)
    mat.diffuse_color = rgba
    if mat.node_tree is None:
        mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = rgba
    return mat


def mesh_object(name, bm, srgb):
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    mesh.materials.append(material(name, srgb))
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def box(name, low, high, srgb):
    """A box from `low` to `high` in its object's space."""
    bm = bmesh.new()
    bm.loops.layers.uv.new("UVMap")
    bmesh.ops.create_cube(bm, size=1.0, calc_uvs=True)
    size = Vector(high) - Vector(low)
    centre = (Vector(high) + Vector(low)) / 2
    for vert in bm.verts:
        vert.co = Vector(c * s for c, s in zip(vert.co, size)) + centre
    return mesh_object(name, bm, srgb)


def cylinder(name, radius, depth, srgb, offset=(0.0, 0.0, 0.0)):
    """A 16-sided cylinder along its object's Z, its caps 16-gons."""
    bm = bmesh.new()
    bm.loops.layers.uv.new("UVMap")
    bmesh.ops.create_cone(
        bm,
        cap_ends=True,
        cap_tris=False,
        segments=16,
        radius1=radius,
        radius2=radius,
        depth=depth,
        matrix=Matrix.Translation(offset),
        calc_uvs=True,
    )
    return mesh_object(name, bm, srgb)


def place(obj, location, rotation=(0.0, 0.0, 0.0), scale=(1.0, 1.0, 1.0)):
    """Puts `obj` at a world transform, rotation in degrees XYZ."""
    euler = Euler([math.radians(r) for r in rotation], "XYZ")
    obj.matrix_world = Matrix.LocRotScale(Vector(location), euler, Vector(scale))


def parent_to_object(child, parent):
    world = child.matrix_world.copy()
    child.parent = parent
    child.parent_type = "OBJECT"
    child.matrix_world = world


def parent_to_bone(child, armature, bone):
    world = child.matrix_world.copy()
    child.parent = armature
    child.parent_type = "BONE"
    child.parent_bone = bone
    bpy.context.view_layer.update()
    child.matrix_world = world


def rows(matrix):
    return [list(row) for row in matrix]


def custom(holder):
    out = {}
    for key, value in holder.items():
        if hasattr(value, "to_list"):
            value = value.to_list()
        out[key] = value
    return out


def record(objects, bones=None, armature=None):
    bpy.context.view_layer.update()
    out = {"objects": [], "bones": []}
    for obj in objects:
        entry = {
            "name": obj.name,
            "type": obj.type,
            "parent": obj.parent.name if obj.parent else None,
            "parent_bone": obj.parent_bone if obj.parent_type == "BONE" else None,
            "matrix_world": rows(obj.matrix_world),
            "properties": custom(obj),
        }
        if obj.type == "MESH":
            mesh = obj.data
            mesh.calc_loop_triangles()
            coords = [v.co for v in mesh.vertices]
            entry["bounds"] = [
                [min(c[axis] for c in coords) for axis in range(3)],
                [max(c[axis] for c in coords) for axis in range(3)],
            ]
            entry["triangles"] = len(mesh.loop_triangles)
            entry["colour"] = list(obj.active_material["srgb"])
        out["objects"].append(entry)
    for name in bones or []:
        bone = armature.data.bones[name]
        out["bones"].append(
            {
                "name": name,
                "parent": bone.parent.name if bone.parent else None,
                "matrix_world": rows(armature.matrix_world @ bone.matrix_local),
                "properties": custom(armature.pose.bones[name]),
            }
        )
    return out


def export(name, expected=None):
    bpy.ops.export_scene.fbx(
        filepath=os.path.join(OUT, name + ".fbx"),
        use_custom_props=True,
        add_leaf_bones=False,
        bake_anim=False,
    )
    if expected is None:
        return
    with open(os.path.join(OUT, name + ".expected.json"), "w", newline="\n") as file:
        json.dump(expected, file, indent=1, sort_keys=True)
        file.write("\n")


def tag_colours(objects, colours):
    for obj in objects:
        obj.active_material["srgb"] = colours[obj.name]


def rigged_watch():
    reset()
    armature = bpy.data.objects.new("WatchRig", bpy.data.armatures.new("WatchRig"))
    bpy.context.scene.collection.objects.link(armature)
    armature["rig_version"] = 2
    for key, value in {
        "CanCollide": False,
        "CanQuery": False,
        "CanTouch": False,
        "Massless": True,
        "CastShadow": False,
        "Material": "SmoothPlastic",
    }.items():
        armature[key] = value
    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.mode_set(mode="EDIT")
    edit = armature.data.edit_bones
    device = edit.new("WristDevice")
    device.head, device.tail = (0.0, 0.0, 0.0), (0.0, 0.0, 0.3)
    dial = edit.new("WristDial")
    dial.head, dial.tail = (0.5, 0.0, 0.02), (0.8, 0.0, 0.02)
    dial.parent = device
    ring = edit.new("WristDialRing")
    ring.head, ring.tail = (0.58, 0.0, 0.02), (0.6, 0.05, 0.3)
    ring.roll = math.radians(10.0)
    ring.parent = dial
    bpy.ops.object.mode_set(mode="OBJECT")
    for name in ("WristDial", "WristDialRing"):
        bone = armature.pose.bones[name]
        bone["is_rigid"] = True
        bone["roblox_types"] = "is_rigid: bool"

    colours = {
        "WristDevice": (1.0, 1.0, 1.0),
        "WristDeviceGlow": (0.18, 0.65, 0.0),
        "WristDeviceGlowRim": (0.635, 0.651, 0.616),
        "WristDevicePlate": (0.0, 0.0, 0.0),
        "WristDeviceStrap": (0.216, 0.216, 0.216),
        "WristDeviceStrapEdge": (0.463, 0.463, 0.463),
        "WristDeviceStrapStripe": (0.137, 0.137, 0.137),
        "WristDial": (0.0, 0.0, 0.0),
        "WristDialGlow": (0.18, 0.65, 0.0),
        "WristDialRing": (0.4, 0.388, 0.392),
        "WristDialRingGlow": (0.18, 0.65, 0.0),
        "WristDialRingInset": (0.0, 0.0, 0.0),
    }

    # The bounds of the device are off its origin, so its part is centred on
    # them and not on the object.
    device = box("WristDevice", (-0.55, -0.6, -0.3), (0.65, 0.65, 0.3), colours["WristDevice"])
    place(device, (0.0, 0.0, -0.1))
    device["grip_offset"] = [0.1, 0.2, 0.3]
    glow = box("WristDeviceGlow", (-0.01, -0.035, -0.035), (0.01, 0.035, 0.035), colours["WristDeviceGlow"])
    place(glow, (0.6, -0.3, 0.2))
    glow_rim = cylinder("WristDeviceGlowRim", 0.05, 0.016, colours["WristDeviceGlowRim"])
    place(glow_rim, (0.59, -0.3, 0.2), (0.0, 90.0, 0.0))
    plate = box("WristDevicePlate", (-0.035, -0.33, -0.23), (0.035, 0.33, 0.23), colours["WristDevicePlate"])
    place(plate, (0.55, 0.0, 0.0), (0.0, 0.0, 30.0))
    plate["label"] = "plate"
    strap = box("WristDeviceStrap", (-0.5, -0.5, -0.2), (0.5, 0.5, 0.2), colours["WristDeviceStrap"])
    place(strap, (0.0, 0.0, -0.1), scale=(1.05, 1.1, 0.55))
    strap_edge = box("WristDeviceStrapEdge", (-0.53, -0.55, -0.32), (0.53, 0.55, 0.32), colours["WristDeviceStrapEdge"])
    place(strap_edge, (0.0, 0.0, -0.1))
    strap_stripe = box("WristDeviceStrapStripe", (-0.53, -0.55, -0.13), (0.53, 0.55, 0.13), colours["WristDeviceStrapStripe"])
    place(strap_stripe, (0.0, 0.0, -0.1), (5.0, 0.0, 0.0))

    dial = cylinder("WristDial", 0.17, 0.22, colours["WristDial"], offset=(0.0, 0.0, 0.01))
    place(dial, (0.55, 0.0, 0.02), (0.0, 90.0, 0.0))
    dial_glow = cylinder("WristDialGlow", 0.165, 0.17, colours["WristDialGlow"])
    place(dial_glow, (0.58, 0.0, 0.02), (0.0, 90.0, 0.0))
    ring = cylinder("WristDialRing", 0.23, 0.09, colours["WristDialRing"])
    place(ring, (0.62, 0.0, 0.02), (0.0, 90.0, 15.0))
    ring_glow = cylinder("WristDialRingGlow", 0.227, 0.05, colours["WristDialRingGlow"])
    place(ring_glow, (0.64, 0.0, 0.02), (0.0, 90.0, 15.0))
    ring_inset = cylinder("WristDialRingInset", 0.19, 0.03, colours["WristDialRingInset"])
    place(ring_inset, (0.65, 0.0, 0.02), (0.0, 90.0, 15.0))

    wrist = bpy.data.objects.new("LeftWristRigAttachment", None)
    bpy.context.scene.collection.objects.link(wrist)
    place(wrist, (0.0, 0.0, -0.3))
    face = bpy.data.objects.new("WristDialFaceAttachment", None)
    bpy.context.scene.collection.objects.link(face)
    place(face, (0.66, 0.01, 0.02), (90.0, 0.0, 90.0))
    numbers = {
        "diamond_height": 0.1103,
        "diamond_slope": 0.8235,
        "divider": 0.0271,
        "radius": 0.1575,
        "round": 0.0126,
        "slope": 0.7244,
        "waist": 0.0473,
    }
    for key, value in numbers.items():
        face[key] = value
    face["green"] = [0.18, 0.65, 0.0]
    face["grey"] = [0.463, 0.463, 0.463]
    face["line"] = [0.0, 0.0, 0.0]
    face["roblox_types"] = "green: Color3, grey: Color3, line: Color3"

    bpy.context.view_layer.update()
    parent_to_bone(device, armature, "WristDevice")
    parent_to_bone(dial, armature, "WristDial")
    parent_to_bone(ring, armature, "WristDialRing")
    for child in (glow, glow_rim, plate, strap, strap_edge, strap_stripe, wrist):
        parent_to_object(child, device)
    for child in (dial_glow, face):
        parent_to_object(child, dial)
    for child in (ring_glow, ring_inset):
        parent_to_object(child, ring)

    for glow in (glow, dial_glow, ring_glow):
        glow["Material"] = "Neon"

    meshes = [obj for obj in bpy.data.objects if obj.type == "MESH"]
    tag_colours(meshes, colours)
    posed = armature.pose.bones["WristDialRing"]
    posed.rotation_mode = "XYZ"
    posed.rotation_euler = (math.radians(30.0), 0.0, 0.0)
    armature.data.pose_position = "REST"
    bpy.context.view_layer.update()
    objects = sorted(bpy.data.objects, key=lambda obj: obj.name)
    expected = record(objects, ["WristDevice", "WristDial", "WristDialRing"], armature)
    export("rigged_watch", expected)
    armature.data.pose_position = "POSE"
    bpy.context.view_layer.update()
    export("rigged_watch_posed")


def unrigged():
    reset()
    colours = {
        "Blade": (0.9, 0.2, 0.1),
        "Grip": (0.1, 0.1, 0.1),
        "Shard": (0.933, 1.0, 0.267),
    }
    blade = box("Blade", (-0.1, -0.05, 0.0), (0.1, 0.05, 2.0), colours["Blade"])
    place(blade, (0.0, 0.0, 1.0), (0.0, 20.0, 0.0))
    grip = cylinder("Grip", 0.06, 0.8, colours["Grip"])
    place(grip, (0.0, 0.0, 0.4), scale=(1.0, 1.0, 1.25))
    shard = box("Shard", (-0.2, -0.2, -0.2), (0.2, 0.2, 0.2), colours["Shard"])
    place(shard, (1.0, 2.0, 3.0), (45.0, 0.0, 30.0))
    meshes = [blade, grip, shard]
    tag_colours(meshes, colours)
    export("unrigged", record(sorted(meshes, key=lambda obj: obj.name)))


rigged_watch()
unrigged()
