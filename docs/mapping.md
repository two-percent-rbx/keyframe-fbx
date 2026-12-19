# Roblox and FBX: the mapping

What rbx-fbx is for: a Roblox instance tree in, an FBX scene out, and back, with nothing a Roblox instance carries left
behind. This is a design, built in the slices Slices lists: slice 1, the generic layer, slice 2, parts and joints,
slice 3, assets, slice 4, materials and images, slice 5, animations, slice 6, skins, slices 7 and 8 and slice 9's face
animation are built (`src/generic.rs`, `src/tree.rs`, `src/native.rs`, `src/shapes.rs`, `src/mesh_file.rs`,
`src/looks.rs`, `src/cards.rs`, `src/takes.rs`, `src/skins.rs`, `src/lights.rs`, `src/cages.rs`), and of the rest
only the rows marked as built today are code. [`classes.md`](classes.md) says, for each of the 348 creatable
classes, whether it has a native form (built or planned) or is generic only.

The rules in [`conversion.md`](conversion.md) are the parts of this that exist: KeyframeSequence to FBX and back (the
clip rules) and FBX to model (Models). This document builds on them. Where it changes one of their rules it says so, and
Changes to the rules today lists every such change.

Words used here:

- **Tree**: the instances converted, one root or several, with everything under them.
- **Node**: an FBX object that stands for one instance: a `Model` node (`Null`, `Mesh` or `LimbNode`) or a `Material`.
- **Custom property**: a `Properties70` entry whose flags hold `U`, as Blender writes one with `use_custom_props`.
- **Generic layer**: every instance as a node with all its properties as custom properties.
- **Native layer**: the FBX form Blender can show and edit (a mesh, a bone, a skin, a material and its images, an
  animation take), for the classes that have one.
- **Card**: a flat mesh the library makes for an instance that has images and no shape of its own, such as a `Decal`, so
  that Blender shows and keeps its images.

## Summary

| Roblox | FBX | Back in Roblox | Today |
|---|---|---|---|
| any instance | a node; an empty (`Null`) when its class has no native form; `roblox_class`, `roblox_id`, its name and every property as custom properties | the same instance | `tree_to_fbx`, `fbx_to_tree`: every instance an empty (slice 1), but parts and joints (slice 2) |
| `Model` and every class under it (`Tool`, `Actor`, `WorldModel`, ...), `Folder`, `Accessory`, `Accoutrement`, `Hat` | an empty; a `Model` at its `WorldPivotData` | the same | `to-model` makes the `Model` |
| `MeshPart` | a mesh, from the mesh file the caller supplies for its `MeshContent` | `MeshPart`, a new `.mesh` file where the mesh changed | `to-model`, `tree_to_fbx`, `fbx_to_tree` (slice 3); a placeholder box without a file |
| `Part` (`Block`, `Ball`, `Cylinder`, `Wedge`, `CornerWedge`), `WedgePart`, `CornerWedgePart`, `TrussPart`, every class under them (`Seat`, `SpawnLocation`, `FlagStand`, `SkateboardPlatform`), and `VehicleSeat` (a `BasePart`, drawn as a block) | a generated mesh, `roblox_class` and `Shape` | the class, sized from the mesh's bounds, its geometry ignored; a `MeshPart` once `roblox_class` is deleted | `tree_to_fbx`, `fbx_to_tree` (slice 2) |
| `UnionOperation`, `IntersectOperation`, `NegateOperation`, `PartOperation` | a mesh of its solved shape (`SolidMeshHolder`), `roblox_class` and every property; an empty where the shape can't be read | the same, from its stored bytes, edited or not; a `MeshPart` of its shape with `--unions-as-meshparts` | `tree_to_fbx`, `fbx_to_tree`, `tree_to_fbx_with` (see Unions, As built) |
| `Motor6D`, `Motor` (its base class) | a bone, its part's mesh parented to it unless the part is skinned | the same | `to-model`, `to-fbx`, `tree_to_fbx`, `fbx_to_tree` |
| `AnimationConstraint` | a bone between its two attachments, as a `Motor6D`'s (the R15 joint of Roblox's Avatar Joint Upgrade) | `AnimationConstraint`, the bone's rest moved in Blender in its attachments' `CFrame`s | `to-fbx`, `tree_to_fbx`, `fbx_to_tree` (see Joints, As built (Avatar Joint Upgrade)) |
| `Weld`, `ManualWeld`, `Snap`, `WeldConstraint`, `RigidConstraint`, and the legacy joints `Glue`, `ManualGlue`, `Rotate`, `RotateP`, `RotateV`, `VelocityMotor` | the welded part's mesh parented to the other's, and an empty for the weld | the joint | `to-model` (`Weld`), `tree_to_fbx`, `fbx_to_tree` |
| `Attachment` | an empty under its part's mesh | `Attachment` | `to-model` |
| `Bone` | a bone | `Bone` | `tree_to_fbx`, `fbx_to_tree` (slice 6) |
| skinned `MeshPart` | a mesh with an FBX skin on its `Bone`s, hung from its armature | skinned `MeshPart` and `Bone`s | `tree_to_fbx`, `fbx_to_tree` (slice 6); `to-model` refuses one |
| `KeyframeSequence` | an animation take, an empty for its settings, and the original sequence stored on it | the original where the take still plays it, a new fit otherwise | `to-fbx`, `to-keyframes`, `tree_to_fbx`, `fbx_to_tree` (slice 5) |
| `SurfaceAppearance` | the part's FBX material, an image per map | `SurfaceAppearance`, image files | no |
| a part's `Color`, `Transparency`, `TextureContent` | the part's own material: its colour, alpha and base colour image | the same | `to-model` (`Color`) |
| `Shirt`, `Pants`, `ShirtGraphic` | an FBX material with the template, in a slot on each body part it covers | the same, image files | no |
| `Decal`, `Texture`, `MaterialVariant`, `TerrainDetail`, `ParticleEmitter`, `Beam`, `Trail`, `FileMesh`, `SpecialMesh` of `MeshType` `FileMesh` | a card (a mesh for the meshes) with its images | the same, image files | no |
| `PointLight`, `SpotLight`, `SurfaceLight`, `Camera` | an FBX `Light` or `Camera` (see Planned forms, As built (slice 7)); a `Camera`'s node is at its `CFrame` | the same | `tree_to_fbx`, `fbx_to_tree` (slice 7) |
| `SpecialMesh` primitive types, `BlockMesh`, `CylinderMesh`, `Beam` and `Trail` ribbons, `CharacterMesh` on its body part | a generated mesh, a ribbon or a quad, a mesh file on the body part (see Planned forms, As built (slice 7)) | the same | `tree_to_fbx`, `fbx_to_tree` (slice 7) |
| `WrapLayer`, `WrapTarget`, `WrapDeformer` on a part | an empty under the part's mesh, with a mesh for each cage it has a file for (see Planned forms, As built (slice 8)) | the same, each cage a mesh file for its property | `tree_to_fbx`, `fbx_to_tree` (slice 8) |
| `NumberPose` in a `FaceControls` Folder under a pose | in its sequence's take, the move along X of a face control bone under that pose's bone (see The face, As built (slice 9)) | the same | `tree_to_fbx`, `fbx_to_tree` (slice 9) |
| `FaceControls` on a dynamic head | its own blob generic; the head's FACS data as a face rig: the face bones on the head's armature, a take of a pose a frame, `Frame<N>` and `RootFaceJoint` on the head's mesh node (see The face, As built (slice 11)) | the same, an edited pose into a new mesh file's FACS data | `tree_to_fbx`, `fbx_to_tree` (slice 11) |
| `Humanoid`, scripts, values, sounds, GUIs and every other class | an empty with custom properties | the same | `tree_to_fbx`, `fbx_to_tree` |
| attributes | a custom property each | attributes | `to-model`, `tree_to_fbx`, `fbx_to_tree` |
| tags | `roblox_tags` | tags | `tree_to_fbx`, `fbx_to_tree` |

## The generic layer

Every instance of the tree becomes a node. An instance whose class has a native form becomes that form (see The native
layer); any other is an empty, at its place where it has one (see Places). Each node carries:

| Custom property | FBX type | Holds | Written |
|---|---|---|---|
| `roblox_class` | `KString` | the `ClassName`; empty for a node that stands for no instance (see Containers) | always |
| `roblox_id` | `int` | the instance's id in the file, from 1 (see Ids) | always |
| `roblox_name` | `KString` | the instance's `Name` | where Blender would change the node's name (see Names); always on a joint's bone |
| `roblox_parent` | `int` | the id of the instance's parent, 0 for none | where the parent isn't the instance of the node's FBX parent, or is a part and the instance a part (see Parents, order and containers) |
| `roblox_order` | `int` | the instance's place among its siblings, from 0 | always |
| `roblox_database` | `KString` | the reflection database's version, `0.728.0.7280895` | on each root |
| `roblox_schema` | `KString` | the properties that database serialises for each class under the root, and their types (see Database versions) | on each root |
| `roblox_tags` | `KString` | the instance's tags (see Tags) | where it has any |
| `roblox_types` | `KString` | the types of attributes the rules today would read as another (see Attributes) | where one needs it |
| `roblox_attributes` | `KString` | the attributes that can't be custom properties of their own | where one can't |
| `roblox_properties` | `KString` | the properties the database doesn't know for the class, or holds as another type (see Unknown properties) | where it has any |
| `roblox_ids` | `KString` | the asset ids the native form holds the files of, and each image's hash (see Assets and ids) | where it has any |
| `roblox_shape_centre` | `KString` | the centre of a union's shape's bounds as a fraction of their extent, `x,y,z` (see Unions) | on a union's mesh whose shape is off its origin |
| `roblox_operands` | `int` | 1: the node is a union's operand container (see Unions; not built) | on that container only |
| `roblox_operand` | `int` | the node's place among its union's operands, from 1 (see Unions; not built) | on each operand only |
| one per property | as Encodings says | a property's value, named after the property; every serialised property but `Name` | for each property the instance holds |
| one per attribute | as Encodings says | an attribute's value, named after the attribute | for each attribute |

So nothing is dropped: an instance with no native form is still a node, and whatever a native form can't hold is still a
custom property on the node.

A property is every property the instance holds in the `WeakDom` that `rbx_binary` or `rbx_xml` read, under its
canonical name (`Color`, not `Color3uint8`; `Size`, not `size`): every serialised property in the file, including those
scripts can't read, such as `MeshPart.PhysicsData`. `Script.Source` is a property like any other, a `String`.

Every property the instance holds is written, its class's default included. Decision: a default isn't a fixed fact. The
reflection database's defaults change between versions (from 700 to 728 `MeshPart.PhysicalConfigData` and
`TextBox.PlaceholderColor3`, from 728 to 741 `Terrain.Materials`), and `rbx_binary`'s serializer fills a property one
instance of a class lacks from its own database's default, so a file holds the reader's default for some instances and
Roblox's for others; leaving one out would let the next reader's database decide it. Coming back, a property with no
custom property (one deleted in Blender, or an instance made there) is set from the reading library's database, so the
file it writes holds every property. The reader's database may be another version than the writer's, which Database
versions covers.

Custom properties are written sorted by name, bytes compared, so the same tree gives the same bytes (see
[`conversion.md`](conversion.md), The same bytes every time).

### Coverage

`rbx_types` 3.1.0, which `rbx_dom_weak` 4.2.0 uses (the versions in `Cargo.lock`), has 41 variants in `Variant`:
Axes, BinaryString, Bool, BrickColor, CFrame, Color3, Color3uint8, ColorSequence, ContentId, Enum, Faces, Float32,
Float64, Int32, Int64, NumberRange, NumberSequence, PhysicalProperties, Ray, Rect, Ref, Region3, Region3int16,
SharedString, String, UDim, UDim2, Vector2, Vector2int16, Vector3, Vector3int16, OptionalCFrame, Tags, Attributes,
Font, UniqueId, MaterialColors, SecurityCapabilities, EnumItem, Content and NetAssetRef. The table under Encodings has a
row for each of the 41.

The reflection database in `Cargo.lock`, `rbx_reflection_database` 3.0.0 (Roblox version 728), counted with a program
that reads `get_bundled()` and isn't in the repository:

- 892 classes: 322 services, 222 not creatable and no service, 348 creatable and no service (536 classes carry the
  `NotCreatable` tag, 314 of them services, so 322 + 222 + 348 = 892). The 348 are in [`classes.md`](classes.md), checked
  against the database by a test. 394 classes declare a serialised property of their own.
- 2,593 serialised properties: canonical properties whose serialisation is `Serializes` (2,567) or `SerializesAs`
  (26). The rest are 1,236 that don't serialise, 65 that migrate to another and 42 aliases, none of which is in a file
  as itself.
- The 2,593 have 36 types: 35 of the variants and `Enum`. By type: Bool 617, Float32 565, Enum 365 (of 250 of the 596
  enums), String 168, Ref 128, Vector3 121, Int32 103, Color3 82, Int64 81, CFrame 66, Content 66, BinaryString 46,
  Vector2 32, Float64 29, NumberRange 22, UDim2 18, ContentId 14, SharedString 13, UDim 12, BrickColor 8, Font 8,
  NumberSequence 7, ColorSequence 4, Attributes 2, PhysicalProperties 2, Rect 2, UniqueId 2, Vector3int16 2, and one
  each of Axes, Faces, MaterialColors, NetAssetRef, OptionalCFrame, Ray, SecurityCapabilities and Tags.
- Five variants are the type of no declared property: Color3uint8, EnumItem, Region3, Region3int16 and Vector2int16.
  They are covered still: `rbx_binary` stores `BasePart.Color` as a `Color3uint8` (it is serialised as one), EnumItem is
  an attribute's type, and a property the database doesn't know can be any type.
- The longest serialised property name is 54 bytes (`AreConstraintTorquesShownForSelectedOrHoveredInstances`, of
  `PhysicsSettings`), under Blender's 63 (see The Blender round trip), so every property can be a custom property of
  its own name.

`Variant` is `non_exhaustive`. A variant added after 3.1.0 is an error that names its type, never a property left out.

### Custom property types

Blender keeps four custom property types through an import and an export (see The Blender round trip): `KString`,
`int` (32 bits), `double` and `Vector` (three doubles). It writes a bool as an `int`, a colour as a `Vector`, an array
of any other length as a `KString` of Python's text of it (`"[1.0, 2.0]"`), an array of three integers not at all (its
exporter stops), and a group as a `KString` of no use. So the generic layer writes those four types only. Decision:
whatever is written survives Blender as written; a value in another type would come back as Python text or not at all.
The reader also takes a `ColorRGB` or `Color` where it takes a `Vector`, as today.

A property's type isn't written beside it: it is the reflection database's type for the class and the name, and the
reader turns the custom property back into that type. The writer's types are listed once, on each root, for a reader
whose database lacks a property (see Database versions).

### Encodings

Numbers in a `KString` are written as the shortest decimal that reads back to the same float (`f32` for a 32-bit value,
`f64` for a 64-bit one), with `inf`, `-inf` and `nan` spelled so, separated by one space. A list in a `KString` is
items split by `,`, an item's fields split by `;`, and `\`, `,` and `;` in a field written `\\`, `\,` and `\;`. A field
that holds an encoded value which is itself a list (a `Font` in `roblox_attributes`) is that value's text escaped once
more as a field. Base64 is the standard alphabet, padded. Vectors and CFrames are in Roblox's own axes, as stored: the
generic layer holds values, not places in the scene, so nothing is turned (see Changes to the rules today).

| Variant | FBX type | Written | Read back |
|---|---|---|---|
| Axes | `KString` | the list of `X`, `Y`, `Z` it holds (`"X,Z"`), empty for none | the same |
| BinaryString | `KString` | base64 | base64; Blender reads a `KString` as UTF-8 and replaces what isn't, so bytes are never written as they are |
| Bool | `int` | 0 or 1 | 0 or 1, or `"false"` or `"true"`, as today |
| BrickColor | `int` | its number (`194`) | a number, or a name such as `"Medium stone grey"` |
| CFrame | `KString` | 12 numbers, `x y z r00 r01 r02 r10 r11 r12 r20 r21 r22` | the same, kept as written; a matrix that isn't a rotation within float32 noise is warned of |
| Color3 | `Vector` | the three numbers, as stored (not taken from linear) | the same |
| Color3uint8 | `Vector` | each channel over 255 | each times 255, rounded; an error past 0 to 255 |
| ColorSequence | `KString` | `time r g b 0` for each keypoint, as `rbx_xml` writes it | the same |
| Content | `KString` | empty for none, the URI for a URI, `ref:` and a Ref for an object (see Refs) | the same |
| ContentId | `KString` | the URI | the same |
| Enum | `KString` | the item's name (`"Neon"`), or its value where the database has no name for it | a name, or a whole number as the value, as today |
| EnumItem | `KString` | `Type.Item` (`"Material.Neon"`), or `Type.value` | the same |
| Faces | `KString` | the list of `Right`, `Top`, `Back`, `Left`, `Bottom`, `Front` it holds | the same |
| Float32 | `double` | the value, widened | the nearest float32, which is the value |
| Float64 | `double` | the value | the value |
| Int32 | `int` | the value | the value |
| Int64 | `KString` | the decimal | a decimal, or an `int`; Blender can't hold an integer past 32 bits |
| NumberRange | `KString` | `min max` | the same |
| NumberSequence | `KString` | `time value envelope` for each keypoint | the same |
| PhysicalProperties | `KString` | `Default`, or `density friction elasticity frictionWeight elasticityWeight acousticAbsorption` | the same; five numbers are an older file's, with `acousticAbsorption` its default |
| Ray | `KString` | `ox oy oz dx dy dz` | the same |
| Rect | `KString` | `minX minY maxX maxY` | the same |
| Ref | `KString` | a Ref (see Refs), empty for none | the instance it names |
| Region3 | `KString` | `minX minY minZ maxX maxY maxZ` | the same |
| Region3int16 | `KString` | the same, whole numbers | the same; an error past 16 bits |
| SharedString | `KString` | base64 | base64 |
| String | `KString` | the string, as UTF-8; NUL, tabs and newlines kept | the same |
| UDim | `KString` | `scale offset` | the same |
| UDim2 | `KString` | `xScale xOffset yScale yOffset` | the same |
| Vector2 | `KString` | `x y` | the same; Blender writes an array of two back as text, so it isn't one |
| Vector2int16 | `KString` | `x y`, whole numbers | the same |
| Vector3 | `Vector` | `x y z` | the same |
| Vector3int16 | `Vector` | `x y z`, whole numbers | the same; an error if not whole or past 16 bits |
| OptionalCFrame | `KString` | empty for none, or as CFrame | the same |
| Tags | `roblox_tags` | see Tags; in `roblox_properties`, the same list as a field | |
| Attributes | a custom property each | see Attributes; in `roblox_properties`, base64 of the bytes `rbx_types` writes them as | |
| Font | `KString` | one item of fields `family;weight;style`, and `;cachedFaceId` where it has one; the weight and style by name (`Bold`, `Italic`) | the same |
| UniqueId | `KString` | 32 hex digits, as `rbx_types` writes it | the same |
| MaterialColors | `KString` | base64 of the 69 bytes `MaterialColors::encode` writes | the same. Decision: one property, `Terrain.MaterialColors`, and never edited in Blender |
| SecurityCapabilities | `KString` | the decimal of its 64 bits | the same |
| NetAssetRef | `KString` | base64 of its bytes | the same |

A `KString` has no length limit that matters: Blender kept one of 5,400,000 bytes (see The Blender round trip). A
union's `MeshData2`, a large `SharedString`, makes the FBX that much bigger.

### Ids

Every node has `roblox_id`, the instance's place in the writer's walk of the tree (roots by order, each instance before
its children, children in order), from 1. Ids name instances inside the file: `roblox_parent` and Refs hold them, so
renaming or moving a node in Blender breaks neither.

Blender copies custom properties when it duplicates an object, a linked duplicate included (run, see The Blender round
trip), so two nodes can come back with one id, and nothing Blender keeps says which is the copy: a copy renamed `Alpha`
sorts before its original `Door`. Of the nodes of one id, the id stays with, in order:

1. the node whose transform still agrees with its instance's generic place (see Places and Conflicts), as a copy is
   usually moved off it;
2. of meshes, the one whose geometry still has the name the library gave it, `#` and the id (`#12`): Blender names a
   copy's geometry with `.001` (run). This says nothing of a linked duplicate, which shares its original's, or of a
   mesh with a modifier, which Blender exports as a new geometry named `.002` and on (run);
3. the first by name, bytes compared.

Each other is given an id after the highest in the file, in name order, and loses its `UniqueId` and `HistoryId`, as
Roblox gives an instance new ones where two collide; Refs to the id stay with the node that kept it. A warning names
every node of the id and which kept it, as the order above can pick the copy (a copy left in place, of an empty, or a
linked one, renamed to sort first), and the user can then move the id in Blender. A node made in Blender has no id and
is given one the same way.

### Refs

A Ref is `#` and the id of the instance it names (`#12`). A Ref to an instance outside the tree, which a caller
converting part of a place can have, is the path from the `DataModel`: names split by `/`, starting with `/`
(`/Workspace/Map/Door`), with `\`, `/` and `#` in a name written `\\`, `\/` and `\#`, and where siblings share the
name, `#` and its place among them from 1. A Ref to an outside instance is named in a warning. An empty string is no
Ref. `Content` that holds an object, an `EditableImage` or `EditableMesh`, is `ref:` and its Ref.

Coming back, an id names the node that holds it. A Ref the library can't resolve, an outside path or an id no node
holds (its node deleted in Blender), leaves the property empty, and the library reports each such property with its
instance and the Ref to the caller, which can resolve an outside path in the place it writes the tree into.

### Parents, order and containers

A node's FBX parent is the node of its instance's parent, except where the native layer puts it elsewhere: a part's
mesh hangs from the bone or the part it is jointed to (see Joints), and a skinned part's from its armature (see Skinned
meshes). Where the FBX parent isn't the node of the instance's parent, `roblox_parent` is the parent's id.

Coming back, an instance's parent is the node `roblox_parent` names, where the node has one that resolves. Otherwise it
is the instance of its nearest FBX ancestor that can be one here, passing over containers, joints' bones (a joint's
bone carries the part it moves, which is the joint's `Part1`, not its child) and, for a part, other parts as well, so
that a part made in Blender under a mesh or a bone is under its `Model`, as `to-model` puts every part today; for a
skinned mesh, it is the instance of its armature. Where `roblox_parent`s make a circle, which only ids edited in Blender
can, every node of the circle takes that fallback instead, with a warning; a circle that remains (an FBX hierarchy has
none, so only through ids) is an error. Decision: without the passing over, a part whose `roblox_parent` was deleted
would become a child of the `Motor6D` that moves it, which is usually its own child, a circle. As the fallback passes
over parts for a part, a part whose parent is a part has `roblox_parent` even where its node hangs from its parent's,
as every node does in slice 1; without it a part under a part would come back under the part's parent.

Siblings come back in `roblox_order`, then by name bytes; a node with no `roblox_order`, one made in Blender, comes
after those with one.

A **container** is a node with `roblox_class` set to the empty string: it stands for no instance, and its children are
the children of the instance of its nearest ancestor that is one. An armature of no instance and the root bone of an
assembly are containers (see Joints). In a file of the tree, a node with no `roblox_class` at all, such as an empty
added in Blender, is a container too, with a warning (a bone Blender adds at a chain's end, named `_end`, without one).

### Places

A node's transform is its instance's place where the instance has one: a part's `CFrame`, a `Camera`'s `CFrame` in the
world, an `Attachment`'s or `Bone`'s `CFrame` on its parent, a `Model`'s `WorldPivotData`. A node of an instance with no place has its FBX parent's place,
an identity local transform, and moving it in Blender changes nothing. A `Model` with no `WorldPivotData` is at the
origin, and comes back with none while its empty is still there. Whether a node is still at its instance's place is
judged in the world, an `Attachment`'s and a `Bone`'s on its parent's world, so that a child's float32 noise through
Blender is measured as its part's is (Blender moved an attachment's place by 2.4e-7 studs on its part in a round trip).

Axes and units are those of Models in [`conversion.md`](conversion.md) (Units and axes): a stud is a Blender unit, and
Blender's `(x, y, z)` is Roblox's `(-x, z, y)`.

### Names

A node is named after its instance. An FBX name can't hold the bytes `\x00\x01`, which part a node's name from its
class, so a NUL in a Roblox name is written as `_` in the node's name. Blender changes names on import (see The Blender
round trip): it adds `.001` to a name another of its kind already has, cuts a bone's at 63 bytes, and its FBX importer
cuts any name past 63 bytes to 55 bytes, `_` and seven hex digits of its SHA-1. The kinds, each a namespace of its own,
are: objects (meshes, empties and armatures together, so a `Model` named `Sword` and its `MeshPart` named `Sword` are
`Sword` and `Sword.001`), materials, and the bones of one armature. It names an object made with an empty name
`Object`. So `roblox_name` holds the true name where Blender would change it: where another node of its kind in the
file has the same name, where it is empty, where it is longer than 63 bytes, where it ends in `.` and three or more
digits, or where it holds a NUL.

Blender also adds `.001` where the scene a file is imported into already has an object of the name, which no writer can
foresee. A name Blender numbers that already ends in a number is numbered from its stem: `Copy.001` taken, it makes
`Copy.002`.

Coming back, a node's name is its instance's, unless it has `roblox_name` and its name is one Blender made of that:
`roblox_name` itself, it with `.` and three or more digits, it with the digits it ends in changed, its first 255 bytes,
its first 63 bytes, or the 55-byte form above, and `Object` with or without digits for an empty `roblox_name`. Then the
instance is named `roblox_name`. Any other name is a rename in Blender, and wins, except that a `.` and three or more
digits at its end are taken off: the writer gives `roblox_name` to every instance whose name ends so, so on a node
without one they are Blender's, added on import into a scene that had the name. Decision: a rename made in Blender
takes effect, and a name Blender made doesn't. A name ending in `.` and digits is given in Blender by setting
`roblox_name`, not by renaming the node, which Blender would number anyway where the name is taken.

A joint's bone is the exception. It is named after the part it moves, as a pose is (see Joints), so its name is never
the joint's: the joint is named `roblox_name`, always written on it, and the bone's name renames nothing. A bone whose
name isn't its part's is warned of, as an animation poses it by its name.

### Tags

`roblox_tags` is the instance's tags as a list (see Encodings): `"Enemy,Fire\, Ice,Boss Room"` is the three tags
`Enemy`, `Fire, Ice` and `Boss Room`. Spaces are kept as they are. Roblox doesn't stop a tag holding a comma, so the
list escapes one, and a tag can't hold a NUL, which `rbx_types` stores them split by.

### Attributes

Each attribute is a custom property named after it, as today, and `roblox_types` names the type of any the rules today
would read as another (an `int` named `is_` is a bool, three numbers named `_color` a `Color3`; see
[`conversion.md`](conversion.md), Properties and attributes). Its types are the `Variant` names (`CFrame`, `UDim2`),
with today's `bool`, `number`, `string`, `Vector3` and `Color3` kept: `bool` is `Bool`, `number` is `Float64` and
`string` is `String`. An attribute's string is a `BinaryString` in `rbx_types`, as the file stores it: it is written as
its text where that is UTF-8, as a game sets it, and as base64 with the type `BinaryString` otherwise. A text custom
property with no type in `roblox_types` comes back as that `BinaryString`, so a file's string attribute is as it was;
an attribute a caller made a `String` in code is written with the type `String`.

An attribute that can't be a custom property of its own name goes into `roblox_attributes`, a list of items
`name;Type;value`, the value encoded as its type's row of Encodings says: one named after a property of its class, one
whose name starts with `roblox_`, and one past 63 bytes, which Blender can't name a custom property (Roblox allows 100).

### Unknown properties

A property the database doesn't know for the class, as a file from a newer Roblox can hold, and every property of a
class the database doesn't know, goes into `roblox_properties`, a list of items `name;Type;value` as `roblox_attributes`
has. Decision: a key of its own, so that coming back an unknown property and an attribute of one name are never taken
for each other. A reader whose database knows one reads it as Database versions says. A property the database knows
but whose value is of another type than the database's, as a `WeakDom` built in code can hold, goes there too, with
its own type, so it comes back as it was. A property that migrates to another (`Decal.Texture` to `TextureContent`,
`BasePart.BrickColor` to `Color`) is written as the property it migrates to, its value migrated, where the instance has
no value of that property itself, as `rbx_binary`'s serializer migrates it. A property the database knows that doesn't
serialise is left out with a warning, as `rbx_binary` leaves it out.

### Database versions

The library that reads a file may have another reflection database than the one that wrote it, and the databases
differ: of the properties 700 serialises, 92 don't serialise as themselves in 728 (21 migrate to another, 3 stop
serialising, 68 are removed), and of 728's, 36 in 741 (11 migrate, 2 stop, 23 are removed). Among them, 741 migrates
`Shirt.ShirtTemplate` into `ShirtTemplateContent` and removes `StarterPlayer.GameSettingsAssetIDFace`. Counted with a
program that reads the databases of `rbx_reflection_database` 2.0.2, 3.0.0 and 3.0.1 and isn't in the repository.

So each root carries the writer's version in `roblox_database`, and its list of properties in `roblox_schema`: an item
for each class of an instance under the root, its fields the class name and then `name:Type` for each property the
writer's database serialises for that class, inherited ones included, the type a `Variant` name or, for an enum,
`Enum.` and the enum's name (`Material:Enum.Material`). Decision: without the writer's list, a property the reader's
database has dropped can't be told from an attribute, as both are custom properties of their own name. The reader
takes the `roblox_schema` of every root as one list, so a node moved under another root in Blender is still read by
it; where two roots list a class differently (two files joined in Blender), each property is read by the list that
has it, and a name two lists give different types is read by its own root's.

The database the library writes and reads with is the one `rbx_reflection_database` bundles (`get_bundled()`), handed
explicitly to `rbx_binary` and `rbx_xml`, as `to_model.rs` already takes the bundled one for its own lookups
(`model.rs` reads a file with `rbx_binary`'s and `rbx_xml`'s defaults today, which this changes). Their defaults,
`rbx_reflection_database::get()` and `rbx_binary`'s `Deserializer::new()`, prefer a local database (`RBX_DATABASE`,
`~/.rbxreflection`), and then `roblox_database` and `roblox_schema` could name a database the library didn't use.
Inside the library the database is a parameter, so a test can hand it another; the public API takes none.

Coming back, a custom property on a node whose class `roblox_schema` lists is a property where the list has it, a
setting where its name starts with `roblox_`, and otherwise an attribute, as today, one added in Blender included. Two
names the list lacks are read by the reader's database instead: one named after a property it has for the class and
doesn't serialise is an error, as today, and one named after a property it serialises, newer than the writer's
database, is an attribute, as the writer wrote it, with a warning. On a node whose class the list lacks, an instance
made in Blender of a class not in the tree before, the reader's database decides, as today. A listed property's
custom property is parsed as the type the list gives it, and then read as `rbx_binary` reads a file with the reader's
database, which turns it into the reader's type:

| In the reader's database | Comes back |
|---|---|
| serialised | the property |
| migrated to another (`Migrate`) | the property the migration names, its value migrated, as `rbx_binary` does; where the node also has that property, the node's own value wins, as the `Content` does over the older `ContentId` |
| known, not serialised | left out with a warning, as `rbx_binary` skips one |
| unknown, the writer's database older | removed since: left out with a warning that names it and both versions, never an attribute |
| unknown, the writer's database newer | kept as a property the reader doesn't know, of the type `roblox_schema` gives, as `rbx_binary` keeps one, with a warning; an enum's value, written as its item's name, is kept as the number the reader's database gives that item, and left out with a warning where the reader's database doesn't have it |

An item of `roblox_properties` is read by the same table. Where the versions differ at all, a warning names both.

## The native layer

A class with a native form is written as that form, and the generic layer carries the rest of the instance on the same
node. Coming back, each property the native form holds is read from it and checked against the generic value (see
Conflicts). Where a native form can't be built, as for a `Motor6D` whose `Part1` is outside the tree, the instance is a
generic empty, with every property, and a warning says why.

### Parts

A part is a mesh node, at its place (see Joints for a jointed part), with its geometry centred on it and filling its
`Size`, as `to-model` reads one back. Its `Geometry`, Blender's mesh data, is named `#` and the instance's id (`#12`),
which tells an original from its duplicate (see Ids); coming back, the name of a geometry means nothing else.

- **`MeshPart`**: the mesh file the caller supplies for its `MeshContent` (see Assets and ids, and Mesh files for the
  versions read), its first level of detail, scaled on each axis to fill `Size` and centred on its bounds, with each
  corner's normal, UV and, where any isn't white, colour. Decision, from building slice 3: the scale is `Size` over the
  bounds of the mesh as read, not over `InitialSize`. `InitialSize` is Roblox's measure of the mesh it was uploaded
  from, and the file Roblox serves can differ from it (a 7.00 file's positions come through Draco), so `Size` over
  `InitialSize` would leave the node's bounds off `Size` by that difference, and coming back the `Size` would be
  changed; filled to its bounds, the `Size` comes back as it was. A face that uses a vertex twice, or the vertices of a
  face before it, is left out, as Blender's importer leaves it out (its `validate`), so that the hash the writer takes
  is the one a trip through Blender gives. A skinned mesh is its geometry at rest with its skin (see Skinned meshes).
  Without a file, or with one the library can't read, it is a placeholder: a box of its `Size`,
  with `roblox_placeholder` set to 1, its `MeshContent` kept as a generic property, and a warning that names the id;
  an edit to the box in Blender makes it a new mesh (see Assets and ids, In).
- **`Part`, `WedgePart`, `CornerWedgePart`, `TrussPart`, and every class under them** (`Seat`, `SpawnLocation`,
  `FlagStand`, `SkateboardPlatform`: the code takes any `is_a` of them) **and `VehicleSeat`** (a `BasePart` and no `Part`,
  with no `Shape`, drawn as a block): a mesh the library generates for the shape, filling `Size`:
  `Block` a box; `Ball` a sphere of 32 segments and 16 rings; `Cylinder` a 32-sided cylinder along X; `Wedge` and
  `WedgePart` a box whose top face is cut from the top back edge to the bottom front edge, as Roblox draws one;
  `CornerWedge` and `CornerWedgePart` the corner wedge Roblox draws, taken to be a pyramid on the bottom face whose
  peak is over the corner at +X, +Y and -Z, its right front top (not yet checked in Studio, see Open questions);
  `TrussPart` a box. Flat faces have flat normals, a ball's are smooth, and a cylinder's side is smooth with flat
  caps. The node carries
  `roblox_class` and, for a `Part`, `Shape`. A round shape is round, never elliptical (run, in Studio): a `Ball` is a
  sphere of its `Size`'s smallest side, and a `Cylinder` is as long as its X and as wide across as the smaller of its Y
  and Z. So the mesh fills no more than that box (`shapes::bounds`), and its bounds give back the `Size` on the sides it
  is not round across only.

  Coming back, a mesh with `roblox_class` set to one of these is that class, its `CFrame` and `Size` from the mesh's
  frame and bounds, and its geometry ignored, with a warning where its hash changed (see Mesh hashes). Each axis whose
  bounds agree with the box the generic `Size` makes the mesh fill keeps the generic `Size`, so an unedited ball or
  cylinder keeps the sides it is not round across. The sides a shape is round across are read as one (all three of a
  ball, Y and Z of a cylinder): where any of them disagrees with that box, each is the bounds', so the diameter
  drawn is the smaller side Blender showed (a ball of `Size` 2, 4, 3 drawn 2 by 2 by 2 and scaled 2 on X comes back 4,
  2, 2), with a warning where the bounds' sides differ, as the shape is drawn round at the smaller. Delete
  `roblox_class` in Blender to make it a `MeshPart` of that geometry; the shape classes' own properties a `MeshPart`
  lacks (`Shape`, `FormFactor`, `style`) are then left out with a warning, not made attributes.
- **`UnionOperation`, `IntersectOperation`, `NegateOperation`, `PartOperation`**: a mesh of its solved shape, coming
  back from its stored bytes (see Unions).

A mesh hangs from another mesh only where a weld joins them, as today, so a part whose parent is a part it isn't
welded to is under the node of its nearest ancestor that is no part, with `roblox_parent`.

**Physics data.** Roblox works out a mesh part's physics from its mesh: `PhysicsData`, `PhysicalConfigData`,
`AeroMeshData`, `UnscaledCofm`, `UnscaledVolume`, `UnscaledVolInertiaDiags`, `UnscaledVolInertiaOffDiags` and
`VertexCount`. Where the mesh's hash changed they no longer fit it, and they are left out, for Roblox to work out again;
that Roblox does so on load isn't checked in Studio (see Open questions). Where the hash is the same they come back.

### Unions

**As built** (`src/unions.rs`): a union is shown, and comes back as it was; or, with the export option, it is made a
`MeshPart` of its shape. Its operands aren't shown, and nothing re-solves a union: the operand design below
(`roblox_operands`, `roblox_operand`, `Tree::unsolved`, and their rows in Conflicts, What can't round-trip, the Blender
run and Open questions) is not built, kept for the day it is wanted.

- **Shown.** A `PartOperation` (every class under it) whose `SolidMeshHolder` reads is a mesh with `roblox_class`: its
  solved shape's triangles scaled by `Size` over `InitialSize`, in its material (the slice 4 look), with every property
  generic as well, `SolidMeshHolder`, `ChildData2` and `PhysicalConfigData` among them. The shape's per-corner colours
  (its operands' colours, as `UsePartColor` is off) and its UVs aren't written. Coming back, an unedited union, its
  mesh's `roblox_mesh_hash` the same, is its stored bytes exactly; one whose mesh was edited in Blender comes back as it
  was, with a warning, as a union's shape is Roblox's to solve. One whose `SolidMeshHolder` doesn't read, or that
  has none (an older `MeshData`, a published union's `SolidModel`), is an empty with every property, with a warning
  that says why.
- **Off its origin.** Roblox doesn't always solve a shape centred on its union's origin: 12 of omni-forge's 185 unions,
  all in `speed.rbxm`, are off by more than 0.0001 studs at `InitialSize` (one by 12 studs); the operands in
  `ChildData2` are in the union's frame too, so the shape is drawn where it is, not centred. A mesh's node is at its
  bounds' centre (see Conflicts), so the union's node carries `roblox_shape_centre`, the centre of its shape's bounds
  as a fraction of their extent on each axis (`x,y,z`, written only where it isn't the origin), and the reader puts the
  union that far from its mesh's bounds, its `CFrame` and its children generic.
- **As `MeshPart`s.** `ExportOptions { unions_as_mesh_parts: true }` with `tree_to_fbx_with`, or `rbx-fbx export
  --unions-as-meshparts`, writes each union whose shape reads as a `MeshPart` at the union's referent, so every Ref to
  it (a `Weld`'s, a `WeldConstraint`'s, a `Model`'s `PrimaryPart`) is a Ref to the `MeshPart`, with the union's name,
  parent, children, tags, attributes and each property a `MeshPart` has, its `InitialSize` the union's. Its mesh is a
  `.mesh` file (2.00) of the shape at `InitialSize`, given by the instance (`AssetKey::Instance`), so coming back the
  `MeshPart` has a new mesh file in `files.json`, which the caller uploads. What a `MeshPart` hasn't (`ChildData2`,
  `SolidMeshHolder`, `UsePartColor`, `FormFactor` and the rest) and the physics data Roblox works out from a mesh are
  left out, listed in one warning. Where the code had to differ from that: a `MeshPart` is centred on its mesh, so one
  made of a shape off its origin is moved to the shape's centre, its `PivotOffset`, the `Attachment`s and `Bone`s under
  it, the `C0` or `C1` of a joint on it and a `WeldConstraint`'s `CFrame0` (its `Part1` in its `Part0`'s frame) moved
  back, so that each stays where it was, while what Roblox places at a part's centre or on its faces (a light, a
  `Sound`, `Fire`, `Smoke`, `Sparkles`, a `ParticleEmitter`, a `BillboardGui`, a `ProximityPrompt`, a `SurfaceGui`, a
  `Decal` or `Texture`) moves with it, with a warning that names it; a `NegateOperation` stays as it
  is, with a warning, as a `MeshPart` of its shape would be solid; a union with `UsePartColor` off is drawn in its
  `Color`, with a warning; and a `MeshPart` file is written at its `InitialSize` when only its `Size` changed in
  Blender, so that its `InitialSize` keeps. A `MeshPart` collides as its shape, where the stored union collided as its
  bounding box (run, in Studio), so a union made a `MeshPart` collides differently.

Decision (the operand design, not built): a union comes back as a union, edited or not. A `PartOperation` (`UnionOperation`, `IntersectOperation`,
`NegateOperation`) holds two things: the parts it was made of, and the shape Roblox solved from them. Neither is a
mesh file Blender can read as it is, and Roblox's solver isn't public, so rbx-fbx never solves one: it carries both,
shows them, and hands an edited union back to Roblox to solve.

**The operands.** `ChildData2` (a `SharedString`, as Studio saves a union now) or `ChildData` (a `BinaryString`, older)
is an ordinary binary `.rbxm` of the operand parts, which `rbx_binary` reads (run: all 35 unions of omni-forge's
`assets/models/cinder.rbxm`). A `NegateOperation` among them holds its own `ChildData2`, wrapping the part it negates;
a union among them holds its own operands, and so on down. An operand's `CFrame` is in the union's own frame at
`InitialSize`, unscaled, and a negate's operand is in the negate's (Studio, a union made with `GeometryService`; run).
So resizing a union in Studio changes only its `Size`, `CFrame` and the rest of its place: `ChildData2`,
`SolidMeshHolder` and `PhysicalConfigData` stayed the same, byte for byte (run).

**The solved shape**, in one of three forms:

- `SolidMeshHolder`, as Studio solves a union now: a `NetAssetRef` whose blob is tagged `SolidMesh`, its extents equal
  to `InitialSize` (run, on all 185 unions of omni-forge's forms). Little-endian: bytes `3`, `1`; a `u32` size (the
  blob's length less 14), a `u32` 0, the size again; `SolidMesh`; a `u32` 0. Then four arrays, each a `u32` count, a
  `u32` 0 and the values as float32s: positions (3 each), normals (3), UVs (2, empty in every union read) and colours
  (4). Then four arrays of per-corner indices into them, in that order, each a `u32` count (the same for all four, a
  multiple of 3), a `u32` 0, and the indices delta-coded, each from the one before (from 0), modulo 2^23: a byte under
  64 adds itself, a byte from 64 to 127 adds itself less 128, and a byte from 128 starts three that make a 23-bit
  big-endian delta, the first less 128. The UV array is empty where there are no UVs. Nothing follows.
- `MeshData`, older: an XOR'd `CSGMDL` mesh, which `rbx_mesh` reads (read).
- A published union: its mesh fields empty and its `AssetId` (or `Content`) naming a `SolidModel` asset, which the
  caller fetches (see Assets of every class).

The node is a mesh with `roblox_class`, at the union's `CFrame`, its geometry the solved shape from whichever form the
union or the caller gives, scaled by `Size` over `InitialSize`. Where there is none, it is a placeholder box of its
`Size` with `roblox_placeholder`, as a `MeshPart`'s. Every property of the union is generic as well, `ChildData2`,
`SolidMeshHolder`, `MeshData`, `PhysicalConfigData` and the rest included, in base64: those are the stored bytes an
unedited union comes back from.

Under the node is a container, `roblox_class` empty and `roblox_operands` set to 1, scaled by `Size` over
`InitialSize`, so that the operands, in the union's unscaled frame, sit where the solved shape shows them. Each operand
is a node under it, hidden (`hide_viewport`), its geometry generated as a part's (see Parts) or, for a `MeshPart`
operand, as a `MeshPart`'s, with its generic properties and look and `roblox_operand`, its place among the union's
operands from 1. Two nodes of one `roblox_operand` (a duplicate made in Blender) are settled as Ids settles two of one
id, the other an added operand. A `NegateOperation` operand is its wrapped part's shape at the negate's place, its class
saying it subtracts; a union operand is written as this section says, its own operands under a marked container one
level further down.

Operands aren't instances of the tree. The nodes under a container marked `roblox_operands`, and only those, are
operands: they have no `roblox_id`, are never given one, and coming back become `ChildData2` again, never the tree's
instances; a node made in Blender under the marked container is an added operand, read as a part. The union's own
children (an `Attachment`, a `Weld`, a `Decal`) hang under its node beside the container, as any part's do, and an
unmarked container under a union, such as an empty a user grouped its attachments under, is an ordinary container (see
Parents, order and containers). Blender kept an object's `hide_viewport`, its parent, its place and its custom
properties through two trips (run). Whether a container scaled unevenly over a turned operand shows it as Roblox does
isn't run.

Scaled in Blender, the union's node gives its `Size` back as a part's does, from its mesh's bounds (see Conflicts); its
operands, in the unscaled frame under the container, are unaffected, and so the union isn't re-solved for it, as
Studio's resize changes none of its union data (above).

**Coming back**, the union is one of three:

| In the FBX | Comes back |
|---|---|
| unedited: the solved shape's `roblox_mesh_hash` the same, none added or removed, and each operand reading back equal to its stored instance: its place and `Size` within Conflicts' noise, every other property and its look exact | the union from its stored bytes, exactly |
| operands edited (moved, resized, recoloured in its look or its generic properties, any other property changed, added under the container, deleted) | the union with a new `ChildData2`, the edited operands written by `rbx_binary` in the union's unscaled frame, and its old solved shape and `PhysicalConfigData` kept; flagged for re-solving |
| the solved shape edited, the operands not | the union from its stored bytes, with a warning that the edit is dropped; delete `roblox_class` to make it a `MeshPart` of the edited shape, whose operand nodes are then dropped with a warning |

Decision: an edited union keeps its old solved shape so that it is still seen and still solid until Roblox solves it
again. Studio doesn't solve a union on load: one whose `ChildData2` was rewritten with an operand moved drew and
collided as the old shape, and one whose mesh fields were emptied was invisible and still solid as the old shape,
which `PhysicalConfigData` holds (run). Studio loaded a union whose `ChildData2` `rbx_binary` wrote again, with no
error, and one written again unedited behaved as the original (run).

A union flagged for re-solving has the tag `RbxFbxResolve` and is listed by `Tree::unsolved()` (and in `files.json`
by the command line). Until it is solved again these are stale: the solved shape (`SolidMeshHolder`, `MeshData`,
`MeshData2`, `AssetId`), the collision (`PhysicalConfigData`, `PhysicsData`, `AeroMeshData`), `TriangleCount`, the mass
properties (`UnscaledCofm`, `UnscaledVolume`, `UnscaledVolInertiaDiags`, `UnscaledVolInertiaOffDiags`), and
`InitialSize` and `Size` where an operand moved past the old bounds. The re-solve is Roblox's: Separate and Union in
Studio, or `GeometryService:UnionAsync` in a plugin, which then removes the tag. The command line never depends on a
plugin: it writes the union, flagged, and the caller decides. Whether Studio's Separate then Union of a written union
puts the operands where they were moved and solves them right isn't checked yet (see Open questions).

### Skinned meshes

A `MeshPart` whose mesh is skinned (`HasSkinnedMesh`) is a mesh node with an FBX skin, as Blender writes one:

- Each `Bone` of the tree is a bone (`LimbNode`) of the armature of its assembly (see Joints), with `roblox_class`
  `Bone`, hung from the bone of what it moves with: its parent `Bone`'s, or for a `Bone` under a part, the bone of that
  part's joint (the root's container bone for the root part), with `roblox_parent` naming its part. It is at its place:
  its parent's frame times its `CFrame`.
- The mesh hangs from its armature's node, not from a bone, at its part's place. Posed, the armature moves its vertices
  once, through the skin. A mesh that hung from its joint's bone as well would move twice: in Blender, a mesh parented
  to a bone of the armature that deforms it, posed 60 degrees, was 2.0 studs off (run). Blender's importer parents a
  skinned mesh to the armature object with an armature modifier whatever the FBX hangs it from, a bone, the armature's
  `Null` or the root, and its exporter writes a mesh so parented at the scene root (run). So coming back a skinned
  mesh's FBX parent says nothing: its parent is `roblox_parent`, or without one the instance of its armature.
- The mesh has a `Skin` deformer with a `Cluster` for each bone its mesh file names: the cluster's `Indexes` and
  `Weights` are the vertices that bone moves and by how much. The weights are in the mesh file the caller supplies
  (version 4.00 and up: a bone list, subsets of bones, up to four bones a vertex). A bone name is the `Bone` of that
  name in the assembly or, where there is none, the part of that name, whose joint's bone the cluster is on: an R15 body
  is skinned so, its mesh bones named after its parts, and its parts jointed by `Motor6D`s (see Open questions, To
  check). A name that is neither is a bone of the skin's own (see As built).
- **The bind pose** is the mesh file's: each bone's record, its frame in the mesh's space taken to the part's place as
  the vertices are, is its cluster's `TransformLink` and the bone's node in the `BindPose`, and the part's place is the
  cluster's `Transform` and the mesh's node there. A bone's `Lcl` values are its instance's place now. Where a `Bone`'s
  `CFrame` isn't its record (a `Bone` moved in Studio after the mesh was made, which Roblox draws as the mesh bent),
  Blender's importer makes the record the bone's rest and the difference its pose (run: a bone exported 30 degrees off
  its bind came in resting at the bind and posed 30 degrees, the mesh where it was exported, and at its bind with the
  pose cleared), so Blender draws the mesh as Roblox does. A joint's bone rests at its joint, which an animation is
  posed against (see Joints and [`conversion.md`](conversion.md), The convention the FBX follows), so a cluster on one
  has the joint's frame as its `TransformLink`, whatever its record is. Roblox bends a part-named bone's vertices by
  its part's `CFrame`, not by the bone's record (run, in Studio: a `Motor6D`'s pivot moved, `C0` and `C1` by the same
  offset, left the skinned mesh as it was), so the record isn't the joint's, and Roblox's own meshes' records are off
  their joints for every real body: nothing is warned of, and the record comes back as stored.
- Coming back, the clusters' weights are written into a skinned `.mesh`, each bone's record from its `TransformLink`;
  the bones are `Bone`s, each `CFrame` from its `Lcl` (but see Conflicts), and `HasSkinnedMesh` is set.

What is lost: a vertex weighted by more than four bones keeps the four largest, scaled to add to 1, with a warning, as
Roblox takes four. A weight of 0 isn't kept, which plays the same. The mesh file's FACS data (a dynamic head's face
poses) has no FBX form until slice 9 (see Planned forms), and a mesh whose hash changed loses it, with a warning.
`MeshPart.HasJointOffset` and `JointOffset` are generic: whether they move a skinned mesh against its bones is a Studio
check (see Open questions). `DoubleSided`, `RenderFidelity`, `CollisionFidelity` and `FluidFidelityInternal` are generic
too, rightly: Roblox makes its own levels of detail, and Blender's backface culling isn't in FBX. How many bones a subset may hold
is 26, as 4.00's layout has 26 slots, and no file Roblox serves uses more (see As built).

A skinned part keeps its joint: a `Motor6D` that moves it is a bone as any joint's (see Joints), carrying no mesh, and
its `Part1` stays generic. Moving that bone in Blender moves the part's vertices through the skin, and a `Bone` under
the part with them, but not the mesh object, which stays at the part's place.

**As built** (slice 6, `src/skins.rs`, `src/native.rs` and `src/mesh_file.rs`), where the code had to say more than the
rules above, or other than them:

- **A bone name that is no `Bone` and no part** is a bone of the skin's own, not an error: Roblox's skinned meshes name
  such bones (a body part's `Root` and `HumanoidRootNode`, a dynamic head's face joints), and an error would refuse
  every avatar. It is a bone (`roblox_class` empty, a container, so no instance) at its record, under its record
  parent's bone, or the assembly's root bone where its record has none, and its cluster binds at its record. A name
  first matches a `Bone` of the assembly, then a part of it (its joint's bone, or the root's container bone), then an
  earlier bone of the skin's own of that name.
- **A record whose cluster binds at a joint's bone** (a part-named bone) **comes back as stored**, whether or not the
  joint moved: the cluster binds at the joint, as an animation poses it there, and the record is the file's, kept in
  `roblox_skin`. Roblox bends such a bone by its part's `CFrame` (run, in Studio), so moving a joint's pivot, its `C0`
  and `C1` by the same offset, which comes back as that `C0` and `C1` from the bone moved in edit mode, changes
  nothing of the mesh, and no new mesh file is written for it. A record of a `Bone` or of a bone of the skin's own
  comes back from its cluster's `TransformLink` where that moved, and as stored where it didn't.
- **`Transform`** is the `TransformLink` inverted times the mesh's world, as Blender writes it (the FBX SDK's own
  convention is the mesh's world alone); Blender's importer reads the mesh's bind from the two together. Each cluster
  has `TransformAssociateModel`, the armature's world, as Blender writes. One `BindPose` a skinned mesh holds the mesh,
  the armature and the clusters' bones, each at its bind. A cluster is written for each bone the mesh file names, not
  for every bone of the armature as Blender writes; coming back a cluster that moves nothing and that `roblox_skin`
  doesn't name is no bone of the skin.
- **What keeps a skin unchanged.** The mesh's node has `roblox_skin`, each of the file's bones an item of its name, its
  parent's name, its cull distance, whether its cluster binds at its record, its record's twelve components in the
  part's space at its `Size` (the rotation as the file has it, the position put there as the vertices are), and
  `roblox_skin_hash`, the SHA-256 of each point's bones by name and weights out of 255. Coming back the mesh file is the
  one it was written with where its geometry's hash, its weights' hash and every stored bone are as written: a bone
  still with a cluster, and a record that binds at its cluster still there within float32 noise (a record whose cluster
  binds at a joint's bone, which the joint moving doesn't change, is always as stored). Otherwise it is a new 4.00 file
  of the clusters, its vertices in the part's space at its `Size` and its bones the stored ones that still have a cluster, then each other bone whose cluster moves a
  point, each record as above, a new bone's cull distance 0. A weight is written out of 255, the four largest scaled to
  add to 255 and the remainder going to the largest remainders; a point no cluster moves goes wholly to the part's own
  bone (the one named after it, else the first) with a warning. A new skinned file sets `HasSkinnedMesh`, and any other
  new file clears it.
- **A subset holds 26 bones**: 4.00 lays a subset out as 26 slots, and of Roblox's 882 skinned files in Studio's cache
  (4.01, 5.00 and 7.00) none uses more. The writer puts the faces in order into subsets, a new one where a face's bones
  don't fit, each with the vertices its faces use, a vertex two subsets use written in each. A 7.00 file's `SKINNING`
  chunk (version 1) is the 4.00 skin, each part after its count: envelopes, bones, names and subsets, every one of the
  685 in the cache read whole.
- **A skinned part a weld holds** is only its geometry, with a warning: a skin hangs from an armature, and a weld hangs
  its mesh from the part it is welded to. Its file is kept as the mesh's.
- **The mesh's parent is always named**, and so is every node's under it: Blender writes a skinned mesh at the top of
  the file, so the fallback can't find its parent, or the parents of what is under it.
- **Places come from `Lcl` values.** The tree reader places each node where its `Lcl` values and its parents' put it,
  not at its `BindPose`, so a `Bone` posed off its bind comes back at its pose, which is its `CFrame`. A `Bone`'s `CFrame`
  is generic where its bone is at its bind, its bind is still the record stored, and the generic value isn't there: an
  export with the armature at rest writes so. A bone whose bind moved, as edit mode moves it, is read as moved.
- **A skinned part's joint** is found coming back by its `Part1`, the generic one: a `Motor6D`'s or a `Motor`'s whose
  bone carries no mesh, or the part an `AnimationConstraint`'s `Attachment1` is in (its `roblox_parent`, which a node
  under a skinned mesh always has).
- **A skinned part's joint's bone moved in edit mode** moves its pivot and leaves both parts where they were, as the
  mesh doesn't hang from the bone: Blender keeps the vertices where they are and rests the bone at its new place. So
  the joint keeps its generic `C0` and `C1` only where its parts are as they put them on each other and its bone is
  where `C1` puts it on `Part1`; otherwise `C0` and `C1` are both the bone's rest on their parts, each by the rule of
  Conflicts, and the parts stay (run: the body's `UpperTorso` bone 0.3 studs up in edit mode came back with the waist's
  `C0` and `C1` 0.3 studs up, every part and `Bone` where it was, and with its takes, exported on frame 10, the same and
  the take whole). The skins' records of the bone stay as they were, and so do their files (see above).
- **A skinned part rides its joint's bone.** Its mesh doesn't hang from the bone, so where the bone is off its bind, as
  an export made posed leaves it, the part and what hangs from its mesh (a welded badge) are moved with the bone, as the
  skin moves its vertices. The posed export rule then holds as for any joint: the pose is baked into `C0` and the parts
  move. The skin's file is read from the mesh at its bind, so it comes back unchanged. Blender itself shows a part
  welded to a posed skinned part (the badge) staying put, as its mesh hangs from the skinned part's mesh object, which
  the pose doesn't move, though it comes back moved with the part.
- **FACS data.** A skinned mesh whose file has FACS data (a 5.00 file's FACS section or a `FACS` chunk) has
  `roblox_facs` 1 on its node. Unchanged, its file comes back with the data. Since slice 11 the data is decoded and is
  the head's face rig (see The face, As built (slice 11)): coming back as a new file, its geometry, weights or a bind
  edited, the file is a 5.00 one with the data, the rig's poses as read. Data that doesn't decode is still dropped from
  a new file, with a warning.
- **Records against their vertices.** A record is taken to the part's place as the vertices are, as the rules say. On
  Roblox's body part meshes the records aren't in the vertices' space (a right lower leg's `RightLowerLeg` record 1.5
  studs above its vertices, its records at a whole body's heights), so a bone of the skin's own stands off the mesh in
  Blender. The mesh is where it should be, as each bone rests at its bind, and the skin comes back exact; where Roblox
  bends such a mesh is the open question Skinned bones.

### Joints

The FBX hierarchy of parts is their joints', as `to-model` reads it: a part's mesh hangs from what it is jointed to, so
moving a part in Blender moves what is jointed to it, as in Roblox. A skinned part's mesh is the exception (see Skinned
meshes).

**Assemblies and their roots.** Parts joined by joints are an assembly. Its root is found as `rig.rs` finds a rig's:
a part that is the `Part1` of no `Motor6D`, `Motor` or `AnimationConstraint`, and of a welded group, the `PrimaryPart` where it
is in the group. From the root the joints are walked in their direction, `Part0` to `Part1`, and a joint that reaches a
part not yet reached is its native form. A joint against the walk (one whose `Part1` is nearer the root), a second
joint on a part, and a joint whose parts are in different assemblies are generic empties, which come back as they
were. So is a joint whose `Enabled` is false: it holds nothing in Roblox, and its native form would show its part where
the joint would put it, not where it is.

**A jointed part's place** is where its joint puts it, as `to-fbx` builds a skeleton: `Part0`'s frame times `C0` times
`C1` inverted, and for an `AnimationConstraint` its attachments' frames. The part's `CFrame` stays generic (see
Conflicts).

**Armatures.** An assembly with a bone has an armature, a `Null` above its bones: the node of the nearest instance
above all the assembly's parts that isn't a part (its `Model`, or a `Tool` or `Accessory`), or a container named
`Armature` under it where that instance has the armature of another assembly too, or holds another's below it: Blender's
importer makes an empty between an armature and another armature's bones a bone of the outer one (run: a `Tool` in a
`Model` that has an armature came back a bone), so no armature's empty is above another's. For the same reason an
armature is never inside a part: an assembly whose instance is in a part (a `Model` of its own joints parented to a
body part) has its armature as a container under the nearest instance above with no part above it, beside the outer
armature, and its parts' meshes hang from its bones there, with `roblox_parent` (run: in the torso of an R15 the
pack's empty, the torso's mesh and the empty between came back bones of the R15's armature). The assembly's root has a bone too, a container, named after the
root part: `HumanoidRootPart` has no joint, but an animation can pose it (see [`conversion.md`](conversion.md), Pose).

- **`Motor6D`, and `Motor`**, its base class (`DesiredAngle` and `MaxVelocity` generic; the test is `is_a(Motor)`, and
  the class comes back from `roblox_class`): a bone (`LimbNode`) named after the part it moves, under the bone of the
  part it hangs from, at the joint's frame, its rest; the moved part's mesh is parented to it, unless the part is
  skinned (see Skinned meshes). That is the convention of [`conversion.md`](conversion.md) (The convention the FBX
  follows, and Rigs under KeyframeSequence to FBX): a pose's name is its bone's, so animations play. The bone's custom
  properties are the joint's (see Names for its name).
- **`AnimationConstraint`**: a bone as a `Motor6D`'s, at `Attachment0`'s frame on `Part0` (`Attachment0`'s parent),
  which is `Attachment1`'s on `Part1`. Its `C0`, `C1`, `Part0` and `Part1` are read-only aliases of its attachments'
  `CFrame`s and parents, not saved: its rest is its two attachments' `CFrame`s, each also an empty under its part's
  mesh, and its serialised `Transform` (the pose it was saved in), `IsKinematic`, `MaxForce`, `MaxTorque` and the rest
  stay generic. Coming back, the bone is the joint, as a `Motor6D`'s is: its rest is read into its attachments'
  `CFrame`s as a `Motor6D`'s into `C0` and `C1`, by the same rule (Conflicts), and an attachment's empty moved off the
  bone is put back where the bone says, with a warning (see As built (Avatar Joint Upgrade)).
- **`Weld`, `ManualWeld`, `Snap`, `WeldConstraint`, `RigidConstraint`** (the welds `rig.rs` moves as one), **and the
  legacy joints**: a weld is any `JointInstance` that is no `Motor`, which adds `Glue` and `ManualGlue` (rigid; `F0` to
  `F3` generic) and `Rotate`, `RotateP`, `RotateV` and `VelocityMotor` (legacy hinges, which at rest hold their parts at
  `C0` and `C1` as a weld does; their angles and runtime rotation stay generic: a `VelocityMotor`'s saved
  `CurrentAngle` isn't applied to `Part1`'s mesh in Blender, as the weld form ignores it, and moving `Part1` alone
  rewrites `C0` and Roblox turns it again on load; the class is deprecated). Each is the moved part's mesh parented
  to the other's, holding it where it is, and an empty for the weld under the moved part's mesh, with its class and
  properties, so its name, attributes and the like come back. Coming back, a mesh under a mesh is a
  `Weld` as today, and the weld empty under it, where there is one, gives it its class and properties. A weld empty
  whose meshes are no longer parented so in Blender is the weld its generic properties say, with a warning: Roblox will
  pull the parts back together.

**As built (Avatar Joint Upgrade)** (`src/native.rs`, `src/generic.rs`), where the code had to say more than the rules
above, or other than them. Roblox's guidance (Studio's best practices, 2026-12-15; the `AnimationConstraint` reference
page, 2026-12-18): R15 avatars spawn with `AnimationConstraint` joints and from 18 February 2027 every R15 game gets
them; `C0`, `C1`, `Part0` and `Part1` are read-only aliases of `Attachment0.CFrame`, `Attachment1.CFrame` and the
attachments' parents, writing them errors; `Transform` works as a `Motor6D`'s and is saved, as are `IsKinematic`,
`MaxForce`, `MaxTorque` and the strengths and dampings. Studio (run, `Players:CreateHumanoidModelFromDescription` on an
empty `HumanoidDescription`): 15 `AnimationConstraint`s, each under its `Part1` and named as the `Motor6D` it replaces,
joining the two `<joint>RigAttachment`s; 14 `BallSocketConstraint`s on the same attachments (each shoulder's on a
`JointRotation` attachment under the rig attachment); no `Motor6D`. In edit mode, moving a rig attachment moved
`Part1` with it, and setting `Transform` moved nothing.

- **The bone is the joint.** The attachments stay empties under their parts' meshes, as other constraints (the ball
  sockets) and other attachments (`JointRotation`) hang from them, so a joint's ends are in the file twice. Coming
  back, the joint keeps its generic attachments where the parts are as they put them on each other (a skinned part's
  joint needs its bone at `Attachment1` too, as its mesh doesn't hang from the bone); otherwise each attachment whose
  place on its part disagrees with the bone is the bone's rest on that part, merged with its stored value component by
  component as `C0` and `C1` are. So a bone moved in edit mode (which carries `Part1`'s mesh, and the attachment under
  it, with it) comes back in `Attachment0`, the part moved off its bone in `Attachment1`, and both for a skinned part's
  joint; a warning names the joints. Decision: an attachment's empty moved on its own, which leaves the bone and the
  part where they were, is put back where the bone says, with a warning, rather than kept to make Roblox move
  `Part1` away from where Blender showed it; to move a joint, move its bone in edit mode. A joint's two empties moved
  together so that the parts are as they put them stay as moved.
- **Exported posed**: as a `Motor6D`'s, the pose is baked into the rest, here `Attachment0` (`Attachment1` unchanged
  where only the bone turned), not `Transform`, which Roblox's `Animator` writes over every frame and which edit mode
  doesn't apply.
- **Parts.** A bone hung in Blender from another part than `Attachment0`'s (or its welded group's), or carrying another
  than `Attachment1`'s, can't change an `AnimationConstraint`'s parts, which are its attachments' parents: it is kept as its attachments
  say, with a warning.
- **Takes, skins and the face** are the `Motor6D`'s: a take keys the bone by its part's name, a skinned part rides it,
  and the face's control bones hang from the head's bone.
- **Tested** (`src/animation_constraints_tests.rs`, `src/skins_tests.rs`): an R15 of `AnimationConstraint`s (the
  R15's `Motor6D`s made so, as Studio makes them) and a mixed one (waist, neck, a shoulder and a hip), near and far, with
  the same armature as the `Motor6D` R15; a bone moved in edit mode, a part moved off its bone, an attachment's empty
  moved, a take and a key moved in it, each coming back as on the `Motor6D` R15; a joint from a part welded to the one
  its bone hangs from, its bone moved; the skinned body of
  `AnimationConstraint`s, its waist raised and posed, as the `Motor6D` body; the face's takes and a clip laid out as
  `MoodNeutral` on the rig, and the real one with `RBX_FBX_MOOD`; a saved `Transform`, `IsKinematic`, `MaxForce` and
  `MaxTorque` set on the neck, generic; with `RBX_FBX_AJU` (ignored) the rig Studio
  built (Roblox's asset, not in the repository); with `RBX_FBX_FORMS` (ignored) omni-forge's forms, each
  `AnimationConstraint` a bone and each form back the same. Through headless Blender 5.3 (ignored): each of those
  unedited, at the default export and the Fixture's, on frame 0 and on frame 10, twice, near and far, each sequence
  back as stored and no joint warned of; the waist's bone moved in edit mode; the R15 exported posed; and a key of
  speed's `Tail20`, deep in its tail, moved 0.01 studs or a tenth of a degree, near and far, back as a new fit that
  holds the move.

### Attachments and bones

- **`Attachment`**: an empty under its part's mesh at its `CFrame`, as today.
- **`Bone`**: a bone, see Skinned meshes. Coming back, a bone with `roblox_class` `Bone` is a `Bone`, one with
  `roblox_class` `Motor6D` (or `Motor`) is that class whether it carries a mesh or not (a skinned part's carries none), and a bone
  that carries a mesh and no class is a `Motor6D`, as today.

### Models and folders

A `Model` is an empty at its `WorldPivotData` (see Places), so moving it in Blender moves what is under it, and so is
every class under it (`Tool`, `Actor`, `WorldModel`, `ProceduralModel`, `HopperBin`, `Flag`, the deprecated `Status`). A
`Folder` (and `GeneratedFolder`), an `Accessory` and its deprecated `Accoutrement` and `Hat`, and every other class with
no place is an empty at its FBX parent's place. An accessory's `Handle` is a part, hung from its body part by the `Weld`
Roblox names `AccessoryWeld` (a `Weld`: there is no `AccessoryWeld` class in 728), and `AttachmentPoint` is generic.

### Animations

A `KeyframeSequence` is an animation take (an `AnimationStack`) on the bones of the assembly it is in or, for one under
no assembly, as Studio's `AnimSaves` keeps them under a rig's `Model`, of the nearest `Model` above it that has one. Its
keys follow the clip rules of [`conversion.md`](conversion.md) (KeyframeSequence to FBX): frame 0 rest, the frame rate,
and each joint that leaves rest keyed at every frame; a held joint, named in `roblox_held`, and one that stays at rest
have no curves. A model may hold several, and each is a take.

Its `Keyframe`s, `Pose`s and `KeyframeMarker`s are the take, not nodes. The `KeyframeSequence` is also an empty, under
the node of its parent, carrying its properties (`Loop`, `Priority`, `AuthoredHipHeight` and the rest), the settings of
[`conversion.md`](conversion.md) (Clip settings) that are a clip's alone, `roblox_nlerp` and `roblox_held`, and
`roblox_sequence`: the sequence itself, with every `Keyframe`, `Pose`, `NumberPose` and `KeyframeMarker` under it and
their attributes, as an `.rbxm`, in base64.

**The take's name** is the sequence's name with `%`, `#` and `|` written `%25`, `%23` and `%7C`, as a URL escapes them,
and `#` and its id after it where another sequence in the tree has the same name. So the name holds no `|` and no `#`
but the id's: a sequence named `Combo#7` is the take `Combo%237`, which no reader takes for id 7. Blender changes a
take's name on each trip (run, see The Blender round trip): its importer names an action `<object>|<take>` and its
exporter writes the take as `<object>|<action>`, so each import and each export adds the armature's name in front; and
its importer cuts a take's name past 63 bytes to its first 55 bytes, `_` and seven hex digits of the SHA-1 of the whole,
so the end of the name, the sequence's own and its id, is what goes. With the armature `Hero_Character_Rig`, the take
`Run#12` comes back from two trips whole, 82 bytes long, and is cut on the third import.

Coming back, the takes are matched to the sequence empties in this order, each empty to one take at most, the takes in
name order:

1. **By id.** The part of the take's name after its last `|`, up to a `#`, unescaped, is the name, and what follows
   the `#` the id, where it is all digits: the take is the empty of that id. A take name in the cut form, 55 bytes or
   fewer, `_` and seven hex digits, as the importer writes one, isn't read so, as the cut can fall inside the id:
   `…|Run#12` can be cut to `…|Run#1_a1b2c3d`.
2. **Through Blender's naming.** For each empty still unmatched, the library replays Blender's naming of its take for up
   to 64 trips, adding the armature node's name in front at each import and each export and cutting the name at each
   import as the importer does; the take whose name the replay reaches is that empty's. This reads a cut name, whose own
   segment is no name: the replay of Blender 5.3's rule gave the names Blender gave, cut and whole, through four trips
   of two takes (run). It can't follow an armature renamed between trips.
3. **By play.** The empty whose stored sequence the take plays, within the unedited level below; of several, the one of
   the take's name, then the lowest id.
4. **By name.** The empty of the take's name.
5. **The last one.** Where exactly one take and one empty are left, as after renaming and editing an action in Blender,
   they are one sequence, named after the take.

Any other take left is a new `KeyframeSequence` under the armature's instance, named after the part of its name after
its last `|`, unescaped (a cut name as it is, with a warning), with the armature's clip settings as today; any other
empty left is its stored sequence, as it was, with a warning that its take is gone.

**Coming back**, the take is played as the converter reads a clip (see [`conversion.md`](conversion.md)), and so is the
stored sequence, at the take's frames. Where they agree at every frame within the unedited level, 0.0001 radians and
0.00005 studs (the approximate level of Thinning keys, there), the stored sequence comes back whole: its keyframes,
their times, easings and names, its markers and every attribute, byte for byte. Where they don't, the take was edited,
and it is fitted again as the clip rules say; then each `KeyframeMarker` and each named `Keyframe` of the stored
sequence is put on the keyframe at its frame, which is added where the fit has none, and the attributes of `Keyframe`s
and `Pose`s are lost, with a warning. Decision: an unedited clip must come back as it was, and the frames alone can't
say what its keyframes were. The level isn't the exact one (0.000005 radians, 0.000002 studs): Blender's re-bake moved
frames by up to 0.0000018 studs in one trip (see [`conversion.md`](conversion.md), `to-fbx` measured), nine tenths of
it, and its float32 noise gathers over trips. The unedited level is about 28 times the noise measured in studs
(0.00005 against 0.0000018) and 48 times that in turns (0.0001 radians against 0.00012 degrees, 0.0000021 radians), 20
and 25 times the exact level; and an edit made in Blender's graph editor that is smaller (0.0057 degrees, 0.00005
studs) can't be seen, so such an edit is lost to the stored sequence.

Where a `KeyframeSequence` can't be a take, as when its poses name no bone of the tree, a pose has a weight other than
0 and 1, or it holds a `NumberPose` (a face's FACS value) other than as Roblox's Animation Editor lays out a face (see
The face, As built (slice 9)), it and every instance under it are generic empties, with a warning.

An FBX with no node that has `roblox_class` is a file of today, a clip or a model, and converts as today (see API).

**As built** (slice 5, `src/takes.rs`), where the code had to say more than the rules above, or other than them:

- **Its one layer is named as the take**, as Blender's exporter names a take's layer. Blender's importer names an
  action `<object>|<take>` only where the layer's name is the take's, and `<object>|<take>|<layer>` otherwise (read,
  `import_fbx.py`'s `blen_read_animations`). The `AnimationLayer` ends in an empty child block (`{ }` in ASCII, the
  13-byte null record after its properties), as Blender writes it: Studio's 3D Importer finds no animation timeline
  in a file whose layer has no block (Studio checks 7, found by bisecting rbx-fbx's file against Blender's; every take
  was so before).
- **One frame rate a file.** A file has one `TimeMode`, so every take of a tree is at one rate: the lowest of the clip
  rules' rates (60, 120, 300, 600, 1000) that each take's own rate divides. A sequence whose rate shares none with the
  takes before it in the walk, as one at 1000 a second beside one at 60, is a generic empty, with a warning. A tree
  with no take writes no `TimeMode`, as before. A standard rate is written as its own `TimeMode`, as the FBX SDK's
  and Blender's tables have it (120 as 1, 100 as 2, 60 as 3, 50 as 4, 48 as 5, 30 as 6, 25 as 10, 24 as 11, 96 as 15,
  72 as 16), and any other as 14, custom, with its `CustomFrameRate`; the reader reads each of those modes, and
  `CustomFrameRate` under 14 and any mode it doesn't know. 30 was written as 14 before, which Studio's 3D Importer
  misreads: a face rig's take at 30 gave 'Animation has no frame 116 …' there, and 6 doesn't (Studio checks 7).
- **Why a sequence can't be a take** is any reason the clip rules refuse it (a pose of no bone, or under another pose
  than its bone's parent's, no frame rate, a late jump, a weight other than 0 and 1, no pose off rest), a
  `NumberPose` that is no face value as slice 9 reads one (see The face, As built (slice 9)), no armature (no assembly with bones it is in, and no `Model` above it that has one), or a rate it
  shares with no other take. A bone is a pose's only where its name is its own in its armature and Blender keeps it: no
  other bone of the armature has it and it is 63 bytes or fewer. Of several armatures in a `Model`, a sequence under
  the `Model` takes the `Model`'s own, then the first in the walk.
- **The take's rest is its frame 0**, as the clip rules have it: Blender writes a bone's static `Lcl` values at the
  scene's current frame, and a take is played against the pose of its first frame.
- **An animated rig's joints and parts are placed at that rest too.** Before the joints and parts are read, each bone
  a take keys takes its `Lcl` values from the take's frame 0, not its static ones, which hold the pose of whatever
  frame the scene was on when Blender exported it: leaving the timeline off the first frame is the normal state after
  editing an animation (run: an R15 with two takes, exported from Blender on frame 10 with the Fixture's settings and
  with the default ones, came back with the waist and the root turned as on that frame and every part moved, and comes
  back the same now). Of the takes that key a bone, the first matched to an empty gives its rest, else the first in
  name order (slice 9 puts the takes that move it before those that hold it still: see The face, As built (slice 9),
  Blender's still bones), so a take made in Blender that starts posed doesn't move the rig; where another puts the bone elsewhere
  on frame 0, past the unedited level, a warning names them. A take made in Blender whose frame 0 isn't the rest
  sets the rest of the bones only it keys, so its first pose goes into their joints' `C0` and its new sequence is
  measured from it, as the clip rules have frame 0 the rest. A bone no take keys keeps its static values, so a pose
  given it in pose mode is read into its joint's `C0` as an edit, by the rule of Conflicts: no take explains it. A rest
  edited in edit mode still comes back as the joint's `C0`, as it moves frame 0 of every take with it (run: the
  `UpperTorso` bone moved in edit mode on the animated R15, exported on frame 10, came back as the same edit on the R15
  with no takes does, its takes whole). Decision: on an animated rig, a pose belongs in a take; one made in pose mode
  and left unkeyed is no longer read into `C0` on a bone a take keys, and is on a bone no take keys. A rig with no
  takes keeps the rule of Conflicts (a posed export bakes the pose into `C0`).
- **Step 2** replays both names the take can have started as, the escaped name and the escaped name with `#` and the
  empty's id, as the reader can't tell which the writer gave; and it replays with the name of the armature the take is
  on in the file, as Blender names the action after the object it animates.
- **Step 3's** "the one of the take's name" is the empty whose instance's name is the take's sequence name (the part
  after its last `|`, up to a `#`, unescaped).
- **A take on no bone** (Blender animating an empty or a mesh) is left out, with a warning; one on the bones of more
  than one armature is read on the first only, with a warning.
- **A take left over** is named after the part of its name after its last `|`, unescaped, without the `#` and id
  that the writer gave it.
- **Blender's copies of a take are left out.** With all actions on, Blender's exporter writes each action on every
  armature whose bones it can move (run: two R15s, one with two sequences and one with one, came back from Blender as
  six takes, each action on both rigs, `Other|R15|Walk` beside `R15|R15|Walk`). A take left over after the matching is
  left out, with a debug log, where it is such a copy of a take matched on another armature: its name, past the
  armatures' names Blender put in front of it, is the matched take's, and it moves its bones as that take moves its
  own, within the unedited level, its other bones still (slice 9). So the copy of an edited action is left out with it. A take of the same name that
  moves its bones otherwise is the user's, and a new sequence.
- **An edited take that can't be fitted** (it leaves every bone at rest, say) gives back the stored sequence, with a
  warning that says the edit is dropped.
- **The stored sequence's `UniqueId`s** are its instances' own; one that is zero, as in a sequence made in code, is
  given a new one when `rbx_binary` writes it, as any instance the tree writes is.
- **A fit loses the tags** of the `Keyframe`s and `Pose`s as well as their attributes, and warns of both; a
  `KeyframeMarker` keeps its own.
- **What Blender's default bake leaves out is no edit.** Blender's exporter, at its default `bake_anim_simplify_factor`
  of 1, leaves a frame out of a curve where it differs from the frame beside it and from the key kept before it by no
  more than a thousandth of the two's size, or a ten-thousandth near 0 (`fbx_utils.py`'s `simplify`), keeps the first
  and the last, and the curve between the keys it keeps strays from the frames it left out past the unedited level.
  Taken through Blender again, its importer bakes that straight line, and the second export keeps frames on it that the
  first left out, off the stored sequence by up to two of Blender's thresholds (run: speed's TailIdle, `Tail04`'s Y
  angle at frame 235 0.0077 degrees off against a threshold of 0.004; the most stayed at two over trips three to five).
  Blender's exporter starts a bone's `Lcl Rotation` curves compatible with `to_euler('XYZ')` of the bone's pose with the
  scene on the frame it exports on (`fbx_utils.py`'s `fbx_object_tx`, called by `export_fbx_bin.py`'s
  `fbx_animations_do` before it bakes), and keeps each frame compatible with the one before (the bake), so a curve keeps
  the branch of its angles it starts in. That pose is the armature's active action's, whichever action is baked: the
  importer makes a file's first take active, and after each action it bakes the exporter puts the active one back and
  sets the scene to the frame again. Blender 5.3's compatible angles (`mathutils`' `to_euler('XYZ', compat)`) are, of
  the rotation's two solutions, each with each angle moved by whole turns where it is more than half a turn from the
  pose's, to within half a turn of it, the one nearer the pose's, summing the three distances (run, in Blender 5.3's
  Python: a rest of 30 degrees about X with the pose at -170 starts at -330, 100 with -100 at -260, and 30 with -140 at
  30; 10 with the pose 179.99 degrees from it stays at 10, and 180.01 from it starts at -350; a rest of 100 about X with
  a pose of 175 about Y starts in the other solution, at (-80, 180, 180), and stays in it, its Y reflected, 180 less the
  angle). So a take's curves can start a whole turn from where an export on frame 0 starts them, or half a turn in the
  other solution, wherever the pose of a take on the armature at some frame is more than half a turn from the rest on an
  axis, and Blender's threshold is of the angles' size (run: on the R15 with its `Root` joint's rest turned 30 degrees
  about X, a take on to 195 degrees, -165, by frame 10, exported there, started at -330, and so did a take beside it
  that sways near 30 where the turning take was the active one; exported on frame 0, both started at 30; `Tail01`'s Y
  angle, from 180 to 195.5 degrees on one trip and from -180 to -164.5 on the trip before). So a take plays its stored
  sequence where, at each frame and bone, the pose is within the unedited level, or it is once each axis of the bone's
  `Lcl` curves takes a value Blender can have given it there: the value the stored sequence gives it, or that value as
  one or two default exports thin the axis (`blender_thinned`, the second in the file's branch of the angles and the
  first in it too or in each branch Blender can have started the curves in on the trip before: `euler_branches`), within
  the unedited level where the axis is keyed at the frame, and where it isn't, one Blender would have left out beside
  the key before it, thinned in the file's branch, or the file's line there to the unedited level, thinned in another:
  that branch's threshold isn't the file's, and any value within the file's of the key before would hide an edit it left
  out (run: below, through Blender). The branches are the starts Blender gives compatible with its angles for the pose
  at every frame of every take on the armature, the take's own as its stored sequence gives it, to Blender's float32
  noise of 0.001 degrees (eight times the noise measured in a turn, above; within it an angle at ±180 is taken on either
  side, an angle half a turn from the pose's either way, and the two solutions where they are that near), and another
  take's as its stored sequence gives it, to the same noise, where it plays that sequence on its own, and otherwise as
  the file's curves give it, to that noise on a frame an axis's curve keys and, on a frame it leaves out, two of
  Blender's thresholds on that axis more, as far as a curve thinned twice is from the frames it left out (run, in
  Blender 5.3's Python: a rest of 0 about X with the pose at 179, 179.5, 179.9, 180, 180.5 or -179.5 degrees starts at
  0, the pose at 180 coming out -179.99999; so beside a take turning `LowerTorso` on to 179, 179.5, 179.9 or 180.5
  degrees a sway flattened 0.45 degrees off is a new fit, and beside one to 180, which Blender's float32 noise can start
  either way, it is read as stored, with a warning). A start a whole number of turns from the file's start is thinned in
  those turns, and one in the other solution half a turn and some turns on X and Z, and on Y, reflected, half a turn and
  some the other way, as Blender's threshold is of the angles' size and a line reflected is a line; near the gimbal
  lock, where neither solution is the file's start turned, none is allowed. A curve whose rest is within half a turn of
  every take's pose at every frame is in its branch on every trip, however far it turns later, and is thinned in it
  only: turned, its threshold would be that of angles near 360 degrees, 0.72 degrees where near 0 it is a
  ten-thousandth, and an edit that size would read as thinned (run: a sway of `LowerTorso` about X through 0, 0.6
  degrees at half a second and 0.3 at a second, its curve in the file made the straight line from 0 to 0.3, 0.45 degrees
  off, came back as the stored sequence when every rotation curve was thinned a whole turn away too, and so did the same
  sway turning on to 181 or 190 degrees by two seconds when a curve was thinned a turn away wherever it reached ±180;
  each is a new fit that holds the line, as is the sway on the R15 resting at 30 degrees where no take's pose is more
  than half a turn from it). Decision: where a take's pose is more than half a turn from a rest, an edit of a curve from
  that rest no larger than Blender's threshold a turn away, 0.72 degrees near 0 and 0.66 near 30, can't be told from a
  trip's thinning, and is read as the stored sequence with a warning that names the take, the bone, the axis and how far
  the curve is off the stored sequence, as an edit up to that size there can't be told from Blender's thinning: a trip
  exported on that frame with that take active thins the curve as the edit does, and an unedited take must come back as
  it was from any frame. The warning is given only where a rotation axis is held at some frame only by a thinning in a
  branch a turn or half a turn from the file's that left out, past the unedited level, a frame the file's own branch
  would have kept (`past_own`): one that differs from the frame before or after it, or from the key kept before it, by
  more than Blender's threshold at the file's own angles; or, where that branch's threshold is the narrower, as on the
  side of ±180 the file's angles are past it, and every frame it leaves out the file's own leaves out too, where a
  second trip, in the file's branch, left out a frame the first kept that the file's own threshold would have left out,
  and with it the frames between the second's keys either side, which differ from the key before by more than the file's
  threshold. Its size is how far the curve is off the stored sequence over the frames read so. A thinning that leaves
  out only frames the file's own branch would leave out beside the same keys is no edit (run: speed's `Tail01` Y,
  thinned from -180 to -164.5 and then from 180 to 195.5, came back at most 0.64 degrees off, every frame the first trip
  left out within the file's threshold; on TailRun the first kept frame 60, 0.374 degrees up from frame 57, where the
  file's threshold of 0.390 keeps 61, and the second left 60 out and the top with it, 195.5 degrees at frame 61, on the
  line from frame 57 to 69, 0.105 past the file's threshold from 57, and it is read with no warning only as near half a
  turn, below). Where the turned threshold is the wider, a sway it leaves out past the file's is warned of by its size
  (run: on the R15 resting at 30 degrees with the take on to 195 by frame 10, its sway's keys flattened in the file to a
  line with every frame keyed: at a level of 90 degrees, -270 a turn back and its threshold 0.54 against 0.18, flattened
  0.30, 0.35 or 0.50 degrees off, and at 45, 0.63 against 0.09, 0.17 off, each came back as stored with a warning of
  that size, where allowing two of the file's thresholds, 0.36 and 0.18, would give one only for 0.50; at 140, 0.44
  against 0.28, 0.28 came back with no warning, 0.29 and 0.43 with one, and 0.44 as a new fit; and at 220, -140 a turn
  back and 0.28 against 0.44, each first trip keeping a frame of the sway's rise the file's threshold leaves out and the
  second leaving it out with the sway, 0.44 with none, 0.45 and 0.55 with one, and 0.56 as a new fit; keyed so, at 22
  levels from 90 to 239 degrees by hundredths of a degree, and rising over 3 to 120 frames at levels from 90 to 242 by
  half degrees, but for the allowance near half a turn below, a sway came back with no warning at most 0.0057 degrees
  past the file's own threshold, the unedited level). Decision: within 36 degrees of ±180, where an axis is held only by
  a thinning in a branch a turn or half a turn from the file's, frames it left out up to 0.2 degrees past the file's own
  threshold are read with no warning, and only those past it with one, as there the two branches' thresholds are near
  alike, and a file's two trips from two starts leave frames out past the file's threshold unedited (`Tail01`'s TailRun,
  above, 0.105 past): so an edit there up to 0.2 degrees past the file's threshold, 0.288 to 0.432 degrees near ±180,
  that a turned thinning can leave is read as the stored sequence with no warning (run: keyed so, at 150 degrees, 0.42
  against 0.30 a turn back, a sway flattened 0.41 off came back with no warning and 0.42 as a new fit; at 175, 0.36 with
  none; at 185, -175 a turn back and 0.35 against 0.37, 0.57, 0.199 past, with none, 0.58 and 0.69 with one, and 0.70 as
  a new fit; at 200, 0.60 with none and 0.61 with one; and through Blender, the sway flattened in the file and the file
  exported once on frame 0, its frames left out of the file's curve: at 185, 0.39, 0.50 and 0.54, 0.02 to 0.17 past,
  came back with none, and 0.60 and 0.68, 0.23 and 0.31 past, with one; at 200, 0.59 with none and 0.62 with one; before
  a thinning in another branch had to be the file's line there, each came back with none). Known limit: a frame the file
  leaves out is held in the file's own branch by any value the stored sequence or its thinning there, once or twice,
  gives that Blender would leave out beside the key before it, so an edit flattening a sway that Blender's thinning then
  leaves out is read as stored with no warning up to about two of the file's thresholds, turned or not (run: the sway
  flattened in the file and taken once through Blender on frame 0 came back with no warning up to 0.36 degrees off at a
  level of 90, threshold 0.18, up to 0.57 at 144, threshold 0.288, and up to 0.70 at 175, threshold 0.35, in a take with
  no turn; through Blender at 185 as above, 0.61, 0.62, 0.65, 0.66, 0.69 and 0.70 came back with none, the file's own
  branch holding every frame). It was so before this reader warned of turned thinnings (5b82536 read such a sway as
  stored up to 0.90 degrees off), and the slack can't simply go, as Blender keeps one of two frames near alike where a
  thinning of the stored sequence keeps the other; narrowing it is planned as a follow-up. So a file whose trips each
  started its curves in one branch reads with none; Blender makes a file's first take active and writes its takes in
  name order, so two trips on one frame can start them in two (run: on the R15 resting at 30 degrees, the take on to 195
  degrees and back to sway near 0, exported on frame 10 and then on frame 0, came back with its sway the straight line,
  0.45 degrees off the stored at the sway's top, within 0.00005 degrees of the file left by the same sway flattened to
  that line and exported once on frame 0; a take swaying near 30 before it turns on to 195, exported on frame 71, in the
  turn, and then on frame 0, with its sway 0.448 degrees off, within 0.004 degrees of its sway flattened and exported
  once; each of the four reads as its stored sequence, with a warning of `LowerTorso`'s curve about X 0.45 degrees off,
  and with the turn on to 170 degrees in place of 195 the flattened sway is a new fit, 0.4 degrees off the take's two
  trips, with none). Over every Blender run below, only `Tail01`'s Y angle, started at ±180, and the turning takes'
  `LowerTorso` X angle were thinned a turn away, and none in the other solution. The noise allowed on an axis is the
  unedited level, a bone's translation's as far from the origin (A bone far from the origin, below): far from the origin
  a kept key carries about 0.001 studs of Blender's float32 noise (run: speed 5000 studs out, its tail bones' keys
  0.0011 to 0.0015 studs off, and `Tail10`'s TailIdle at frame 100 0.00017 studs off a value Blender would leave out by
  0.00011). An edited key is off every one of those values past it, and is seen. Only a bone with Blender's rotation
  order (XYZ) and no pre- or post-rotation is read so. Run: five of the game's clips (`walk`, `run`, `idle`, `jump`,
  `combat/block`) on the R15, one trip with Blender's default bake, each came back whole (each came back fitted again
  before), and a key of each moved a degree came back as a new fit; `walk` through three trips at the default came back
  whole (from the second it was fitted again before, its left-out frames back as keys up to 0.0004 studs off);
  omni-forge's forms near and far, on frame 0 and on frame 10, twice; the R15 resting at 30 degrees with the take
  turning on to 195 and the one swaying near 30 beside it, near and far, through the default and the Fixture's exports
  on frame 0 and on frame 10 and then the default's on frame 0 and on frame 10 (exported on frame 10 and then on either,
  both takes came back fitted again where only a curve starting at ±180 could be thinned a turn away, and the swaying
  take did where only a take's own poses could start its curves; now each comes back with a warning of its sway 0.45
  degrees off, as on the second trip the swaying take, first in name order, is the active one and starts the curves at
  30, and with none from every other two trips and every one; and named so that the turning take is first in name order,
  it is the active one on both trips on frame 10, and both come back with no warning); and a key of speed's `Tail20`
  moved 0.01 studs or a tenth of a degree came back as a new fit, near and far. With the bake settings of
  [`conversion.md`](conversion.md)'s Fixture (`bake_anim_simplify_factor` 0.000001) every trip comes back whole.

### Materials

An FBX `Material` is an instance's node (a `SurfaceAppearance` or clothing), a part's look, or a card's.

- **`SurfaceAppearance`**: the `Material` on its part's mesh, named after it, carrying its `roblox_class` and generic
  properties. Its maps are images (see Assets and ids), on the connections Blender's exporter and importer use for a
  Principled BSDF:

  | `SurfaceAppearance` | FBX `Material` property | Blender |
  |---|---|---|
  | `ColorMapContent` | `DiffuseColor` | Base Color |
  | `ColorMapContent`'s alpha, where `AlphaMode` is `Transparency` | `TransparencyFactor` | Alpha |
  | `NormalMapContent` | `NormalMap` | a Normal Map node into Normal |
  | `RoughnessMapContent` | `ShininessExponent` | Roughness, as it is |
  | `MetalnessMapContent` | `ReflectionFactor` | Metallic, as it is |
  | `EmissiveMaskContent` | `EmissiveFactor` | Emission Strength |

  `DiffuseColor`'s value is the part's `Color`, shown where the image is removed. `AlphaMode` `Overlay` and `TintMask`,
  `Color` (the tint), `EmissiveStrength`, `EmissiveTint` and `ResampleMode` have no form in Blender here and stay
  generic. Coming back, the part's `Color` is never read from a `SurfaceAppearance`'s material.
- **A part's look**: a `Material` with no `roblox_class`, holding the part's `Color` as `DiffuseColor` (linear, as
  today), its `Transparency` as `TransparencyFactor`, and its `TextureContent` image, for a `MeshPart` with no
  `SurfaceAppearance`, on `DiffuseColor`. Each part has its own, named after the part. Decision (the owner's): one
  material per part, so recolouring one part in Blender recolours that part alone. A part duplicated in Blender shares
  its material with the original, as Blender's duplicate keeps material links by default (read), so recolouring
  either then recolours both; each comes back with the colour of the material in its slot.
- **Clothing** (`Shirt`, `Pants`, `ShirtGraphic`): see Clothing.

A `MeshPart` with a `SurfaceAppearance` has it as its material and no look: Roblox draws the `SurfaceAppearance` over
`TextureContent`, which stays generic and isn't asked for. Only a `MeshPart`'s first `SurfaceAppearance` is its
material; one under anything else, or a second, is a generic empty with its maps' URIs, warned of, and its maps aren't
asked for (decision, from building slice 4: Roblox draws a `SurfaceAppearance` only on a `MeshPart`, read, and a
material is in the slots of the meshes it covers, which such an instance has none of).

Coming back, a look's `DiffuseColor` is the part's `Color` and its `TransparencyFactor` its `Transparency` where they
disagree with the generic values (a `Color3uint8` compared by its bytes, channel by channel, a channel that agrees
keeping its generic value), as a place is. A look is the first material in
the mesh's slots with no `roblox_class`; a mesh with none keeps its generic values.

`Material` (the enum) and `MaterialVariant` (a name; the variant itself lives in `MaterialService`) are generic
properties of a part.

### Clothing

Decision (the owner's): clothing is a texture on the body, not a mesh of its own. A `Shirt`, `Pants` or `ShirtGraphic`
is one FBX `Material`, the instance's node as a `SurfaceAppearance` is, carrying `roblox_class`, `roblox_parent` (a
material has no FBX parent), its generic properties, and its template on Base Color (`DiffuseColor`):
`ShirtTemplateContent`, `PantsTemplateContent`, `ShirtGraphic.TextureContent`.

The material is in a slot of every body part it covers, the parts of the character it is directly under (the `Model`
with the `Humanoid`), by name (read: Roblox's documentation and the DevForum, not run):

| Clothing | R15 | R6 |
|---|---|---|
| `Shirt` | `UpperTorso`, `LowerTorso`, `LeftUpperArm`, `LeftLowerArm`, `LeftHand`, `RightUpperArm`, `RightLowerArm`, `RightHand` | `Torso`, `Left Arm`, `Right Arm` |
| `Pants` | `UpperTorso`, `LowerTorso`, `LeftUpperLeg`, `LeftLowerLeg`, `LeftFoot`, `RightUpperLeg`, `RightLowerLeg`, `RightFoot` | `Torso`, `Left Leg`, `Right Leg` |
| `ShirtGraphic` | `UpperTorso` | `Torso` |

A body part's faces use the top layer: the `Shirt` on the torso and arms, the `Pants` on the legs (and the torso where
there is no `Shirt`). The part's own look stays in a slot of its own, and a
`ShirtGraphic` is in a slot no face uses, as Blender shows one image a channel (below). The template shows right only on
a body mesh UV-mapped to Roblox's clothing template, as Roblox's R15 and R6 meshes are (read); on a placeholder box it
is stretched over each face.

A known limit: where a template is transparent, Roblox draws the part's `Color` under it, and Blender doesn't. Its
importer links the image's alpha to Alpha even where the file linked none (run: the material `Look_Shirt` came back with
Alpha from `ShirtTemplate.001`), so the body shows through there, not its colour; the Mix node that could lay the
template over the colour is lost on export (run, below). What comes back is unaffected.

Coming back, clothing is read from any slot of any mesh by its `roblox_class`, one instance for each `roblox_id`
however many slots hold it, and the faces' assignment is ignored: moving faces between slots in Blender changes
nothing. A clothing material that lost every slot is gone, as its instance is. A `Shirt`, `Pants` or `ShirtGraphic`
with no body to wear it (not directly under a character, or under one with none of the parts above) is a generic empty
with its template's URI, and its image isn't asked for. So no clothing is a card. Decision (from slice 4's review):
only clothing that is a child of the character's `Model` is worn, as Roblox puts it there; a `Shirt` deeper down, in a
`Folder` or an `Accessory`, is kept, not worn, as a character doesn't wear it there either (inferred).

Layers stay separate materials. Decision: a composite of the layers in one image can't be edited back into its layers.
In Blender (run, below), each material keeps one image a channel: a Mix node into Base Color lost its image, two
images on `DiffuseColor` kept the last, an image on a channel of the FBX's own was dropped, and a UV Map node was lost,
falling back to the mesh's first UVs.

### Cards

An instance with images and no shape of its own is a card: its node is a flat mesh, not an empty, with a `Material` of
its images on the channels SurfaceAppearance's table gives, so Blender shows the images and keeps them through a trip
(an image on no material isn't kept). The card's geometry is the library's, named as a part's is (see Parts), and is
ignored coming back; its images are written back as files (see Assets and ids). Coming back, a mesh whose `roblox_class`
is a card's class is that instance and never a part: a `Decal`'s card hangs under its part's mesh, and would otherwise
read as a part welded to it.

| Class | The card | Images |
|---|---|---|
| `Decal` | a quad on its part's `Face`, filling it | `TextureContent` on Base Color; `NormalMapContent`, `RoughnessMapContent`, `MetalnessMapContent` as SurfaceAppearance's |
| `Texture` | the same, its UVs tiled by `StudsPerTileU` and `StudsPerTileV` and offset by `OffsetStudsU` and `OffsetStudsV` | as `Decal` |
| `MaterialVariant`, `TerrainDetail` | a quad of `StudsPerTile` | `ColorMapContent`, `NormalMapContent`, `RoughnessMapContent`, `MetalnessMapContent`, `EmissiveMaskContent` |
| `ParticleEmitter` | a quad one stud across at its parent's place | `TextureContent` |
| `Beam`, `Trail` | slice 7: a ribbon from `Attachment0` to `Attachment1`, a quad between a `Trail`'s attachments; a quad one stud across at its parent's place where either isn't in the tree (see Planned forms, As built (slice 7)) | `TextureContent` |
| `FileMesh`, `SpecialMesh` of `MeshType` `FileMesh` | the mesh file for its `MeshContent`, scaled by `Scale` (in the file's own units) and moved by `Offset` | `TextureContent` on Base Color |
| `SpecialMesh` of another `MeshType`, `BlockMesh`, `CylinderMesh` | slice 7: a generated mesh, its part hidden (see Planned forms, As built (slice 7)) | `TextureContent` on Base Color |
| `CharacterMesh` | slice 7: the mesh file for its `MeshContent`, on the R6 part its `BodyPart` names, that part hidden (see Planned forms, As built (slice 7)) | `BaseTextureContent` on Base Color, `OverlayTextureContent` on Emission |

Clothing is no card (see Clothing). A `SpecialMesh` card is a mesh like a `MeshPart`'s: an edit gives it a new mesh
file.

**What a `Decal` or `Texture` holds beyond its images** (read, the database: 728's `Decal` also serialises `Color3`,
`Transparency`, `UVOffset`, `UVScale`, `Rotation`, `ZIndex` and `AutoLocalize`). `Color3` is the card's material colour
(`DiffuseColor`, unclamped: a tint past 1 is written past 1, and compared in linear space coming back, channel by
channel, each channel that agrees keeping its generic value; Blender's Base Color stops at 1, so a channel past 1 that
comes back at 1 is kept, through an edit to another channel too, and Blender can't set one. So lowering a channel past
1 to exactly 1 in Blender can't be seen, as Blender stores Base Color capped at 1 either way; anything below 1 is seen)
and `Transparency` its
`TransparencyFactor`; `UVOffset`, `UVScale` and `Rotation` are the card's UVs, as
a `Texture`'s tiling is (on top of it, for a `Texture`). Each is also a generic property, and coming back each is native
where it disagrees (a colour or alpha edited in Blender; the UVs are the card's geometry, which is ignored, so those
stay generic). `ZIndex` and `AutoLocalize` are generic. (Inferred from how Roblox applies them; to check in Studio.)

**The cards as built (slice 4).** A `Decal` or `Texture` is a card only on a part with a mesh, and a file mesh only
under a part; elsewhere each is a generic empty and its images aren't asked for. Each card's node is at its parent's
place, its geometry in its node's space:

- **`Decal`, `Texture`**: a quad as large as its part's `Face` (`Enum.NormalId`: Right, Top, Back, Left, Bottom,
  Front), 0.001 studs off it so Blender doesn't draw the two in one plane, facing out. Its UVs run 0 to 1 from the
  bottom left as the face is seen from outside, the top face's up its back edge and the bottom face's its front;
  a `Texture`'s are then the studs from that corner less `OffsetStudsU` and `OffsetStudsV`, over `StudsPerTileU` and
  `StudsPerTileV`; then each is turned by `Rotation` about the quad's centre, scaled by `UVScale` and moved by
  `UVOffset` (inferred, to check in Studio).
- **`MaterialVariant`, `TerrainDetail`**: a quad of `StudsPerTile` lying flat, facing up.
- **`ParticleEmitter`**: a quad a stud across, facing front (Roblox's -Z). A `Beam` or `Trail` is one too where either of its
  attachments isn't in the tree; otherwise slice 7's ribbon or quad (see As built (slice 7)).
- **File mesh**: the mesh file, centred on its bounds, scaled to its bounds times `Scale`, and moved by `Offset`. A
  file mesh whose file wasn't given is a placeholder box of `Scale` with `roblox_placeholder`, and comes back as it was,
  as a `MeshPart`'s does. Coming back, an edited one is a new `.mesh`: the node's geometry, centred, divided by `Scale`
  so it is in the file's units again. An unchanged one is a file with its old URI, as a `MeshPart`'s is.

A card's material is named after it: a `Decal`'s or `Texture`'s colour is its `Color3` and its transparency its
`Transparency`, and every other card's is white and opaque. The geometry of a card other than a file mesh is the
library's: an edit to it is warned of and left out, but for a generated primitive's size and place and a ribbon's widths
(slice 7).

### Planned forms

Each is a design from a class audit of every creatable class (see [`classes.md`](classes.md)), built in slices 7 to 9
(see Slices): lights, the camera, the mesh classes, ribbons and `CharacterMesh` first, **built in slice 7, where As built
(slice 7) after them says what the code does differently from what is written here**; then layered clothing's cages,
**built in slice 8, with As built (slice 8) after them**; the face and curve animations last. What each
says is marked **run** (Blender 5.3.1, headless, on scratch files), **read** (Blender's `io_scene_fbx` source,
rbx-fbx's source, the reflection database or Roblox's documentation) or **inferred**, as the rest of this document
marks it. Every form keeps the generic layer on its node, as every native form does, so a value the form can't hold is
still a custom property.

#### Lights: `PointLight`, `SpotLight`, `SurfaceLight`

A `Model` node of type `Light`, with a `NodeAttribute` `Light`, under its parent's node (a part's mesh or an
`Attachment`'s empty), carrying the generic layer on the `Model` node.

| Roblox | FBX `Light` property | Blender | Survives a trip |
|---|---|---|---|
| class | `LightType`: 0 point, 2 spot (and 2 for `SurfaceLight`, below) | light type | point and spot, run |
| `Color` | `Color` | Color | run |
| `Brightness` | `Intensity`, `Brightness` times 100 | `energy` = `Intensity` / 100 (read: `blen_read_light`); the exporter writes `energy` * 100 * 2^exposure (read) | run |
| `Shadows` | `CastShadows` | Shadow | run |
| `SpotLight.Angle`, `SurfaceLight.Angle` | `OuterAngle`, degrees, the whole cone | `spot_size` | run, 70 degrees exactly |
| (none) | `InnerAngle` = `OuterAngle` (a hard edge) | `spot_blend` 0 | Blender writes it back as `spot_size * (1 - blend)`; ignored coming back |
| `Face` | the node's turn: FBX lights shine down local -Y (read: `MAT_CONVERT_LIGHT`) | direction | run: a spot turned 30 and 45 degrees kept its direction to 4 decimals through two trips |

Generic: `Range` (Blender writes `DecayStart` as a constant 25 and never reads it, and FBX has no range: read),
`Enabled` (Blender writes `CastLight` always true and never reads it: read), and every property again as custom
properties.

**Place.** A light in a part is at the part's centre, one in an `Attachment` at the attachment (inferred from how Roblox
draws them; to check in Studio). The light has no place of its own, so moving it in Blender changes nothing, with a
warning, as for any node with no place. A `SpotLight` points out of its `Face` in its parent's frame (an attachment's
axes for one in an attachment).

**`SurfaceLight`.** FBX has an area light (`LightType` 3) and Blender writes one, but its importer maps only 0, 1 and 2
and makes anything else a point light with no size (run: an area light came back `POINT`, size gone; read:
`blen_read_light`). So a `SurfaceLight` is written as a spot (type 2) at the centre of its `Face` on the part, pointing
out of the face, `OuterAngle` its `Angle`; `roblox_class` keeps it a `SurfaceLight`. The face's area isn't shown.

**Coming back.** The class is `roblox_class`. `Color`, `Brightness`, `Shadows` and `Angle` are native where they
disagree with the generic values (Conflicts' float32 noise). `Face` is the nearest of the six directions to the light's
direction in its parent's frame; one more than noise off an axis is warned of, as Roblox can't aim a light in a part
other than by `Face` (aim one in an attachment by turning the attachment). A light whose node came back of another type
(a spot made a point in Blender) keeps its generic `Angle`.

**Blender.** Run: a point, a spot and a sun light, with object custom properties (`roblox_class`, `Range`), through two
trips: type, energy, colour, shadow, spot size and blend, place, direction and custom properties came back the same.
Read: the light's data-block custom properties are read on import but not written on export
(`fbx_data_light_elements` writes none), so the generic layer goes on the object (the `Model` node).

#### The camera: `Camera`

A `Model` node of type `Camera` with a `NodeAttribute` `Camera`, at its `CFrame`. A `Camera`'s node is already at its
`CFrame` (built, as a part's place is: see Places); this is the FBX camera. FBX cameras look down local +X (read:
`MAT_CONVERT_CAMERA`), Roblox's down -Z, so the node is turned to match.

| Roblox | FBX | Blender |
|---|---|---|
| `CFrame` | the node's transform | the camera's place and direction |
| `FieldOfView` (vertical, degrees, with `FieldOfViewMode` `Vertical`) | `FilmHeight` 0.945 in (24 mm), `FilmWidth` 16/9 of it, `FocalLength` = 24 mm / (2 tan(`FieldOfView` / 2)) | `lens`, `sensor_width`, `sensor_height`; Blender's `angle_y` is then the field of view |
| (none: Roblox's near plane is fixed, its far plane the render distance) | `NearPlane` 0.1, `FarPlane` a large constant | clip start and end; ignored coming back |

Generic: `Focus`, `CameraType`, `CameraSubject`, `HeadLocked`, `HeadScale`, `VRTiltAndRollEnabled` and
`FieldOfViewMode`. Where the mode is `Diagonal` or `MaxAxis`, the lens is worked out as if vertical and `FieldOfView`
stays generic, with a warning. Coming back, `CFrame` is from the node (native, as a part's), and `FieldOfView` is 2
atan(`FilmHeight` / (2 `FocalLength`)), native where it disagrees.

**Blender.** Run: a camera (lens 40, sensor 30 by 20 mm, clip 0.1 to 500) through two trips kept lens, sensor size,
clip, place, direction and its object's custom properties. Its `sensor_fit` (`VERTICAL`) came back `AUTO`: the importer
never sets it (read), so Blender's viewport fits the sensor's width to the render's wider side. Hence the 16:9 sensor:
with Blender's default 1920 by 1080 render the viewport's vertical angle is the field of view (inferred from Blender's
fit rule; the numbers read back are exact either way). Read: the importer ignores `FieldOfView`, `FieldOfViewX` and
`FieldOfViewY` and reads only `FocalLength`, `FilmWidth`, `FilmHeight`, `NearPlane` and `FarPlane`. A camera's
`FocalLength` can be animated through Blender's FBX (read: `b'd|FocalLength'` in the importer), should a camera take ever
be wanted.

#### `SpecialMesh`, `BlockMesh` and `CylinderMesh`

A `DataModelMesh` under a part replaces how Roblox draws the part. Cards has the row for a file mesh only.

- **`SpecialMesh`** with `MeshType` `Brick`, `Sphere`, `Cylinder`, `Wedge`, `Head`, `Torso`, `Prism`, `Pyramid`,
  `ParallelRamp`, `RightAngleRamp` or `CornerWedge`: a generated mesh, as a part's (a box, a wedge; the rest their
  Roblox shapes), filling the part's `Size` times `Scale`, moved by `Offset`. Studio showed (run): `Sphere` stretches to
  an ellipsoid filling it; `Cylinder` runs along X, as a `Cylinder` part does, and `Head` is round along Y; both are
  round, never elliptical, as long as the size along the axis and as wide across as the smaller of the other two.
  For `FileMesh`, `Scale` scales the mesh file's own units, not the part's `Size` (inferred from Roblox's behaviour: Cards'
  "scaled by `Scale`" is right for that type alone).
- **`BlockMesh`**: a box of `Size` times `Scale` at `Offset`. **`CylinderMesh`**: a round cylinder along the part's Y
  (unlike a `Part`'s cylinder, along X; run, in Studio), as long as `Size` times `Scale` along Y and as wide across as
  the smaller of its X and Z, at `Offset`.
- Generic: `VertexColor` (tints the texture), `Bevel`, `Bevel Roundness` and `Bulge`.
- With any of them Roblox doesn't draw the part's own shape, so the part's mesh is hidden (`hide_viewport`, which Blender
  keeps: run in slice 2), not shown overlapping the card.
- Coming back as cards do: the geometry is ignored and the class is `roblox_class`, but for the size and place (As built
  (slice 7)).

#### `Beam` and `Trail`

Cards puts them at their parent's place, but Roblox draws a `Beam` between `Attachment0` and `Attachment1` and a `Trail`
between its two attachments as they move. Better: a `Beam`'s card is a ribbon from `Attachment0` to `Attachment1`,
`Width0` to `Width1` wide, bent by `CurveSize0` and `CurveSize1` over `Segments`; a `Trail`'s card is a quad between its
attachments. The geometry is ignored coming back, as a card's is, but for a `Beam`'s widths (As built (slice 7)).

#### `CharacterMesh`

Cards gave it a `Scale` and an `Offset` it doesn't have: its properties are `BaseTextureContent`, `BodyPart`,
`MeshContent`, `OverlayTextureContent` and `OverlayTextureId` (read, the database). It sits under an R6 character's
`Model`, not under a part, and replaces the R6 part its `BodyPart` names (`Head`, `Torso`, `LeftArm` as `Left Arm`,
`RightArm`, `LeftLeg`, `RightLeg`: inferred from the `BodyPart` enum). So its card, the mesh file for `MeshContent` with
its textures, goes on that part's mesh, and that part's own box is hidden; with no such part, it is a card where it is.

#### As built (slice 7)

What the code does, where it differs from the design above or settles what it left open. Marked **run** (Blender 5.3.1,
headless, on files rbx-fbx wrote, through one or two trips), **read** or **inferred**.

**Lights** (`src/lights.rs`). A `Light` node is a `Model` of type `Light` under its parent's node, with a `NodeAttribute`
`Light`. Differences from the table:

- `Color` is written **linear** (`Color3` is sRGB, Blender's colour is linear, as a material's `DiffuseColor` already is),
  per channel, and read back with `read_colour`'s rule (a channel that agrees keeps its generic value, one past 1 is
  kept). Run: a `Color3` of (1, 0.5, 0.25) is Blender's (1, 0.214041, 0.050876), and an edit of the colour in Blender
  (linear 1, 1, 0) is `Color3` (1, 1, 0).
- `OuterAngle` is `Angle` clamped to 1 to 180 degrees (Blender's range; read: its importer divides by `OuterAngle` for
  the blend, so 0 would fail) and `InnerAngle` equals it; the generic `Angle` stays where it agrees with the clamped
  value, so an `Angle` outside 1 to 180 comes back as it was. Run: 70 comes back as `spot_size` 69.99999967 degrees.
- `Intensity` is `Brightness` times 100, `DecayType` 2, `DecayStart` 25, `CastLight` true, `ShadowColor` black, as
  Blender writes a light. Run: `Brightness` 2.5 is `energy` 2.5. A `SurfaceLight` is a spot (type 2), as designed.
- **The light's node has the axes of an FBX light**, not Blender's object axes as a part's has: the node's own +Y
  points opposite the light. Blender's `MAT_CONVERT_LIGHT` makes that Blender's -Z, so a light's direction in Blender
  is the light's. The node's frame is the parent's rotation turned so that -Y is the `Face`'s normal: Right, Top,
  Back, Left, Bottom, Front take -Y to +X, +Y, +Z, -X, -Y, -Z. A `PointLight` has its parent's rotation. A `SurfaceLight`
  is at the middle of its face (its parent's position plus half the part's extent along the normal); every other light
  at its parent's. Run, on a block turned 30 degrees: the `Top` spot shone along Blender's +Z, the `Back` surface light
  along (-0.5, 0.866, 0) from 3 studs out of the block's middle, a spot in an attachment turned 45 degrees along
  (0.9659, -0.2588, 0), all to 4 decimals.
- A light's `Face` is read as the nearest of the six face normals to the light's direction in its parent's frame, and a
  direction more than 0.001 radians off warns. A light moved in Blender (its node isn't where its parent puts it) warns
  and stays; it has no place of its own. A light turned to another face has that `Face`. A light that came back as a
  point light in Blender keeps its generic `Angle` (the reader needs `LightType` 2 to read the cone).
- **Absent properties.** Blender's exporter leaves a property out of a light that equals its default, and its
  `Definitions` for the light (run) hold the *camera's* template under the name `FbxLight`, so the file can't be trusted
  for a default. The reader takes an absent `Color` as white, `Intensity` as 100, `CastShadows` as true and
  `OuterAngle` as 45 degrees, as the exporter and importer do (read).

**The camera.** `FilmHeight` is 24 mm in inches, `FilmWidth` 16/9 of it, `FocalLength` = 12 mm / tan(`FieldOfView` / 2),
with `FieldOfView` clamped to 1 to 120 degrees (Roblox's range) in what is written, and `FieldOfView`, `FieldOfViewX`
and `FieldOfViewY` written too for other readers. `NearPlane` is 0.1, `FarPlane` 1000. The camera's node has the axes
of an FBX camera: its +X looks along Roblox's -Z and its +Y is up, so its own axes are the `CFrame`'s times a fixed
turn. Run: a camera of `FieldOfView` 55 turned 20 degrees at (10, 5, -3) imported with lens 23.0518 mm, sensor 42.667
by 24 mm, `angle_y` 54.99999925 degrees, clip 0.1 to 1000, looking along (0.342, -0.9397, 0) with up +Z (Roblox's
(-0.342, 0, -0.9397) taken through Blender's axes), `sensor_fit` `AUTO`, as designed; a lens edited to 24 mm came back
`FieldOfView` 53.1301 and the camera moved 2 up came back 2 studs higher. A `FieldOfViewMode` other than `Vertical`
warns when written and keeps the generic `FieldOfView`; the clip planes are ignored coming back.

**`SpecialMesh`, `BlockMesh`, `CylinderMesh`** (`src/cards.rs`). A card whose geometry is the shape filling the part's
`Size` times `Scale`, at `Offset`, and the part's node hidden: a `Visibility` of 0 on the part's `Model`, which Blender
imports as `hide_viewport` and keeps (run: every such part came back hidden, every other not). The shapes:
`Torso`, `Brick`, `BlockMesh` a block; `Sphere` an ellipsoid (`Shape::Ellipsoid`) filling the box; `Wedge`,
`RightAngleRamp`, `CornerWedge` the part shapes of those names; `Cylinder` a cylinder along X, `Head` and `CylinderMesh`
a cylinder along Y, each round, its length the box's along the axis and its diameter the smaller of the other two
(`cards::primitive_bounds`; run, in Studio, where each was drawn so); `Prism` and `ParallelRamp` a triangular prism, its
ridge along X over the middle of the top; `Pyramid` a square pyramid. `Prism`, `Pyramid`, `ParallelRamp`,
`RightAngleRamp` and `CornerWedge` are deprecated `MeshType`s (the `MeshType` enum's documentation page), kept for old
places, and their shapes here are **inferred** from their names, as Roblox's own meshes weren't read. `Head` and `Torso`
are **approximations**: Roblox's head is a rounded cylinder and its torso tapers, where these are a plain cylinder and
a box. The mesh's bounds are the box it fills exactly (run: a sphere, pyramid, prism, wedge, corner wedge, brick, torso
and `BlockMesh` each had the extents of `Size` times `Scale`, and the offset was the middle of the bounds); a cylinder's
or head's are that box's length and its smaller cross side twice. Coming back, a changed
hash is warned of and left out; where the hash is unchanged and the size or middle of the bounds differ, each axis whose
bounds agree with the box the generic values make the shape fill keeps its generic value, and each that doesn't has its
`Scale` times the bounds over that box's side (the bounds over the part's `Size` where the shape fills it), and `Offset`
the generic one moved by the difference (the sides a shape is round across are one, as for a part's `Size`). Each comparison allows the noise of the card's distance from the origin, as a
part's place is compared (a sphere or a head turned 23 degrees at (5000, 50, 3500) comes back with no `Offset` through
Blender; run). Scaling the card's object scales about the part's middle, so `Offset` scales with it: an object
scaled 2 on Blender's X changed `Scale` x by 2 and `Offset` x by 2 (run). A change to the shape (an edit of vertices
that isn't a scale) is warned of and left out, as before.

**`Beam`, `Trail`.** A `Beam`'s card is a ribbon: `Segments` (default 10, at most 64) quads of two points a ring, `Width0`
wide at the first ring and `Width1` at the last, along the cubic Bézier from `Attachment0` to `Attachment1` with control
points `CurveSize0` along the first attachment's X axis from it and `CurveSize1` along the second's from it, its width
across the chord and Roblox's up (or the first attachment's X where the chord is vertical), UVs 0 to 1 across and
along. **Inferred**: the direction `CurveSize1` bends (equal values bend the ribbon one way, as an arch). A `Trail`'s card
is the quad of its two attachments and the points a stud behind them along the first's +Z (inferred: a trail has no shape
at rest). Where either attachment isn't in the tree, either is the one-stud quad of before. Coming back, `Width0` and
`Width1` are the first ring's and last ring's width where either differs from the generic one (run: the first ring's
two vertices pulled apart in Blender gave a new `Width0`, with `Width1` unchanged; the node scaled 1.5 across, edited in
the FBX, gave both widths 1.5 times); the curve and the segments are ignored, and a ribbon edited along its course (the middles of its rings moved, or its
vertices added) is warned of and left out: a `Beam`'s `roblox_mesh_hash` is the hash of the middles of its rings, so
a width edit that keeps the middles doesn't change it. A `Trail`'s card is ignored, with the warning of a card's edit.
Run: unedited, both come back exactly, at (5000, 50, 3500) too.

Lights, cameras and ribbons far from the origin: a light's `is_moved` and a card's reads allow the noise of the distance
of its place and its ancestors', as parts' do. Run: a model of 11 lights and 6 cameras and one of 11 primitives, 3 beams
and parts, at (1000, 50, 700) and (5000, 50, 3500), came back with no difference, directly and through Blender.

**`CharacterMesh`.** A card as a file mesh is (the mesh file for `MeshContent`, centred on its bounds, a placeholder box
where none was given), hanging from the R6 part its `BodyPart` names (`Head`, `Torso`, `Left Arm`, `Right Arm`,
`Left Leg`, `Right Leg`, among its `Model`'s children), at that part's place, and that part hidden, so its FBX parent is
not its instance's parent (`roblox_parent` carries that). With no such part it is a card where it is. `BaseTextureContent`
is the card's material's Base Color image and `OverlayTextureContent` its Emission image (**inferred**: Roblox draws
the overlay over the base; a material has no such layer). Coming back it is a mesh file as a `FileMesh`'s is, an
unchanged one with its old URI. `tree_to_fbx` asks for its `MeshContent` and both images.

Not changed: a file without these classes converts as before (omni-forge's 57 clips and `watch.fbx` give byte-identical
files). The mixed fixture's `PointLight`, `SpotLight` and `SurfaceLight` now come back through a native form, exactly,
including through Blender.

#### Layered clothing's cages: `WrapLayer`, `WrapTarget`, `WrapDeformer`

Each cage is a mesh node, hidden (`hide_viewport`), under its part's mesh at its origin `CFrame`, named as Roblox's
importer names cages: the accessory's name with `_InnerCage` and `_OuterCage` (read, Roblox's clothing specifications).

| Instance | Property | Mesh | At |
|---|---|---|---|
| `WrapLayer` | `ReferenceMeshContent` (the inner cage; from memory, to check) | `<part>_InnerCage` | `ReferenceOrigin` |
| `WrapLayer` | `CageMeshContent` (the outer cage) | `<part>_OuterCage` | `CageOrigin` |
| `WrapTarget` | `CageMeshContent` (a body's outer cage) | `<part>_OuterCage` | `CageOrigin` |
| `WrapDeformer` | `CageMeshContent` | `<part>_Cage` | `CageOrigin` (its use to check in Studio) |

Each cage mesh carries the `roblox_class` of its wrap and the property it is (`roblox_cage`), so coming back it is that
property's new `.mesh` file (or, unchanged by its hash, its old URI), never a part. Generic: `ImportOrigin`,
`BindOffset`, `Order`, `Puffiness`, `ShrinkFactor`, `AutoSkin`, `Enabled`, `Stiffness`, `HSRAssetId`, `HSRData`,
`HSRMeshIdData`, `TemporaryCageMeshId` and `TemporaryReferenceId`. Roblox matches cages by vertex and UV (read), so a
cage whose vertex count or UVs changed is warned of. `WrapTextureTransfer` (`ReferenceCageMeshContent`, UV bounds) stays
generic until this is built and its use is known.

Inferred from the runs of slices 2 and 3 (hidden meshes with their place, parent and custom properties came back
through two trips, and geometry arrays, UVs included, came back the same); **not run for cages themselves**. Needs the
meshes of slice 3. Built in slice 8; As built (slice 8) says what the code does differently.

#### As built (slice 8)

What the code does (`src/cages.rs`, with the writing in `src/generic.rs`), where it differs from the design above or
settles what it left open. Marked **run** (Blender 5.3.1, headless, on files rbx-fbx wrote), **read** or **inferred**.

**Roblox's convention, followed.** Read on Roblox's Creator Hub, *Create cages*
(`create.roblox.com/docs/art/modeling/cage-meshes/create-cages`) and the clothing specifications: a cage is named after
the mesh it fits with `_InnerCage` or `_OuterCage`; an outer cage alone imports as a `WrapTarget`, both as a
`WrapLayer`; a cage's vertices and UVs aren't to be added, deleted or changed, as Roblox pairs inner and outer
vertices by UV. And on the API reference: `ReferenceMeshContent` is the inner cage (the open question is settled, read),
`CageOrigin` and `ReferenceOrigin` are the cage's offset from its `MeshPart`, and `ImportOrigin` is where the world's
origin was while it was made, which the deformer doesn't use. So a cage is named `<part>_InnerCage`, `<part>_OuterCage`,
or for a `WrapDeformer`, which Roblox's importer doesn't name, `<part>_Cage`; `<part>` is the wrap's part's name, the
`Handle` of an accessory, not the accessory's.

**Differences from the design.**

- **Not hidden** (run). A cage is written visible. Blender's FBX importer reads `Visibility` 0 as `hide_viewport`, and
  an object disabled in viewports that nothing depends on has no world matrix worked out: Blender 5.3.1's exporter wrote
  each hidden cage at the scene's origin, as its local place (`matrix_local` is taken from the stale `matrix_world`),
  and every origin came back wrong. After the import (run): hiding a cage with `H` (`hide_set`, the view layer's eye)
  is safe, and a cage hidden so still follows its part when the part is moved; but a cage disabled in viewports
  (`hide_viewport`, the monitor icon) doesn't follow its part, so moving the part then gives its cages wrong origins,
  **with no warning**, as the reader can't tell a cage left behind from one moved on purpose. Hide cages with `H`.
- **A container, not its wrap's class.** A cage's node has an empty `roblox_class` and stands for no instance, as an
  empty container does; `roblox_cage` names the property it is. Its parent is the wrap's node, an empty at the wrap's
  part (a wrap has no place of its own), scaled with it (below); the cage's local transform is its origin on the part.
  Coming back, the wrap is
  the nearest node above the cage that is an instance, so a cage moved under another node of the same wrap still comes
  back to it.
- **The mesh is the file's vertices as they are, scaled with its part** (settled in Studio, run): not
  centred on its bounds, as a part's mesh is, and scaled along each of the part's axes by its `Size` against
  `InitialSize` (1 where the part has no `InitialSize`). Roblox's body scaling resizes `MeshPart`s and layered
  clothing still fits them, and Studio drew a cage scaled with `Size` over `InitialSize`; unscaled, every cage on a
  scaled avatar would sit off its body in Blender, and an edit made to fit it would go back at the wrong scale. The scale is the
  `Lcl Scaling` of the wrap's empty, along its part's axes, which its cages inherit: a cage's own `Lcl` is its plain
  origin and its vertices are the file's, so Blender's float32 storage keeps them exact, and a turned origin is
  scaled along the part's axes, as the part's mesh is, not its own. So the origin's place on the part scales with the
  part too (likely right, judged from Studio screenshots): an origin 0.05 studs up a part scaled 1.2 is drawn 0.06 up.
  Roblox's API reference doesn't say whether `CageOrigin` is in the part's scaled or unscaled space; scaled is what
  keeps a cage off its part's centre where it was against the mesh it fits. `CageOriginWorld` reports the origin
  unscaled in Studio, so it isn't to be read for the place of a cage.
- **The wrap's scale divided out** (run). Coming back, a cage's world is taken through the inverse of its wrap's
  world scale, whatever made it: the scale written, a part scaled in Blender, or the wrap's empty scaled itself. So a
  part scaled in Blender and a `Size` changed are one: the cage's file comes back unchanged and its origin exact,
  uniformly or along one axis with a turned origin (which Blender then shears in the world), and the part's new
  `Size` is its own edit, by the rules of Conflicts. A point moved in the world comes back moved by that distance over
  the scale; a cage scaled itself in Blender is a new file. A scale given to the wrap's empty itself is dropped,
  with a warning: the wrap's world scale isn't its part's `Size` against `InitialSize` as they come back (which hold a
  scale of the part in Blender), or for a part with no `InitialSize` the part's own scale in Blender. A wrap with
  children, written unscaled, and a part whose mesh is a new file, whose `InitialSize` is the new mesh's, aren't
  checked.
- **A part with no `InitialSize`** (run): a `Part`, whose cages are written unscaled. Scaled in Blender, its cages
  scale with it and come back unchanged, as above, but its `Size` can't carry that scale to Roblox or the next export,
  which draws the cages at their files' size on the larger part; it warns. Storing the `Size` written wouldn't help:
  it would last only the one trip, as the tree has nowhere to keep it but a property Roblox doesn't have.
- **A wrap with children of its own** has its cages written unscaled, with a warning, as a scale on its empty would
  scale its children's places too (a turned child would be sheared). Coming back is as above.
- **Its hash.** `roblox_mesh_hash` on a cage is the SHA-256 of a mesh file of its triangles at their file places, with
  face normals, not normalised: a cage that comes back scaled other than its part, or with any vertex moved, is a new
  file. `roblox_cage_uvs`
  hashes its point count and each corner's UV; a new file whose hash differs warns that Roblox may no longer pair its
  vertices.
- **What a new file loses.** A new cage file is a version 2.00 mesh with one vertex per point and UV, and normals
  averaged per point and UV as Blender shades it. `roblox_cage_loses` lists what the given file had that it can't hold
  (`skin`, `FACS`), and a new file warns of each.
- **A file not given.** A cage whose file wasn't given, can't be read or has no faces has no mesh, and the wrap keeps
  its URI as a generic property (a part's mesh would be a placeholder box). `assets_needed` asks for every cage of a
  wrap on a part with a native shape, the wrap its user.
- **Its origin, per component** (run). Coming back, the origin is the cage's world against its part's world, and where
  it doesn't agree with the generic value within the node's float32 noise it is merged with it component by
  component (`merged_cframe`): a cage moved up its part's Y changes only `CageOrigin.Y`. Moving or turning a cage is
  no new file; editing its mesh is.
- **The URIs.** The wrap's cage properties are written empty and their URIs go to its `roblox_ids`, as a part's mesh
  does. Coming back a cage's file is `<id>.<property>.mesh`, `previous` the URI, `is_unchanged` where its hash matches;
  the older `CageMeshId` or `ReferenceMeshId`, where a file holds one, is left empty with it.
- **Edits that are dropped warn**: a cage with no wrap above it, a cage of a property its wrap's class hasn't, a second
  cage of one property (each left out), a cage the FBX held that has no mesh any more (its property comes back
  empty, with no file), a part with no `InitialSize` scaled in Blender, and a scale of the wrap's empty itself
  (above).

**Generic, as designed**: `ImportOrigin`, `BindOffset`, `Order`, `Puffiness`, `ShrinkFactor`, `AutoSkin`, `Enabled`,
`Stiffness` and the HSR and temporary ids. `WrapTextureTransfer` stays generic only. A wrap whose parent isn't a part
with a shape is a generic empty, its URIs kept.

**Run** (Blender 5.3.1, headless): a `WrapTarget` on an `UpperTorso` on its waist, a `WrapLayer` with both cages on a
skinned `Handle` of an `Accessory`, a `WrapDeformer` on a `Part`, near the origin and at (5000, 50, 3500): unedited
through the default export and the Fixture's settings, each at frame 0 and 10, and the default export twice, every
file unchanged, each cage's corners exact, and the model equal (`compare_models`), the torso scaled from its
`InitialSize` (1.25, 0.75, 1.25); a cage vertex moved in Blender a new file, the jacket's skinned mesh unchanged; a
point of the scaled torso's cage moved a quarter stud in the world, back a quarter over 1.25 along the file; the
cages hidden with `H` and their parts moved, every file unchanged and every origin as it was; the torso and the cape
(a `Part`) scaled in Blender by 1.2, by 1.5 along X and by 1.5 along Blender's Z (Roblox's Y, about which the body
cage's origin turns), every file unchanged, every origin exact and each part's `Size` scaled. **Not run**: a cage
from a real Roblox layered accessory, and what a `WrapDeformer`'s cage is for (a Studio check).

#### The face: `FaceControls`, a dynamic head's FACS data, and `NumberPose`

What Roblox holds (read): `FaceControls` serialises one property, `InternalOverrideFACSData` (a `BinaryString`); its
`JawDrop`, `LeftEyeClosed` and the rest aren't serialised. The face is in the head `MeshPart`'s mesh file: face bones
the head is skinned to and, for each FACS pose, those bones' transforms (and combination correctives). Roblox's own
importer reads a head (read, Roblox's "create basic heads" page) as a head mesh skinned to face joints under a root face
joint; an animation with frame 0 neutral and one FACS pose a frame after it; and, on the head mesh, string custom
properties `Frame0`, `Frame1`, ... naming each frame's pose (`JawDrop`, combinations as `Funneler_JawDrop_Pucker`) and
`RootFaceJoint` naming the root joint. It uses bones, not blend shapes.

Two parts:

1. **The face rig**, from the mesh's FACS data: the face bones as bones of the head's armature (from slice 6's skins), a
   take named for the head holding one pose a frame, and `Frame<N>` and `RootFaceJoint` on the head's mesh node, as
   Roblox's importer wants them, so a head that went through rbx-fbx also imports into Studio as a dynamic head. Coming
   back, the poses are read from that take's frames into a new mesh file's FACS data; unedited (the head's mesh hash and
   the take within the unedited level), the mesh's FACS data comes back as it was.
2. **Face animation** (`NumberPose`s in a `KeyframeSequence`, today forcing the whole sequence generic): a `BlendShape`
   deformer on the head with a `BlendShapeChannel` for each FACS control the sequence uses, each shape the head posed by
   that control's FACS pose (baked from the rig), and the `NumberPose` values as the channel's `DeformPercent` (the value
   times 100) keyed in the sequence's take. Coming back, a channel's curve is the `NumberPose` values and the shapes'
   geometry is ignored. Shape keys are what Blender's FBX carries for an animated face: it writes and reads animated
   `DeformPercent` and `FocalLength`, never an animated custom property (read: the importer's animation links).

`FaceControls`' own blob stays generic; the instance marks the head. The head's `Frame<N>` and `RootFaceJoint` custom
properties read as attributes today and must be the face map on a head with FACS data, and the face rig's take must be
kept out of the takes matched to `KeyframeSequence`s. Needs the mesh file's FACS chunk decoded (mesh 6.00 and 7.00 are
chunked, see Mesh files) and slice 6.

**Blender (run).** A skinned cube with shape keys `JawDrop`, `LeftEyeClosed` and `Funneler_JawDrop_Pucker`, through two
trips, kept their names, their geometry (a moved vertex exactly), the armature modifier and static values (0.3 and 0.75
came back exactly). An animated value came back baked at every frame, with the scene take's one frame shift (keyed at
0 and 10, imported at 1 to 11, as bone takes are). **With `bake_anim_use_all_actions` on, Blender's default and the mode
Animations relies on for several takes, no shape key animation was written at all** (no `AnimationStack` in the file); it
is written only with that option off, and then as one take of the scene. So face animation and several takes per file
conflict on the Blender side: an open question for the face slice (see Open questions).

#### Curve animations: `CurveAnimation` and its curves

`CurveAnimation` is the Animation Editor's curve clip. Under it (confirmed on clips the Animation Editor saved, Studio
checks 7; built in slice 10, see As built (slice 10)) is a `Folder` for each joint, named after its part and nested as the joints are, each holding a
`Vector3Curve` `Position` and an `EulerRotationCurve` (or `RotationCurve`) `Rotation` of three `FloatCurve`s, and
`MarkerCurve`s for markers; each `FloatCurve`'s keys, interpolation and tangents are in `ValuesAndTimes`, a
`BinaryString` (read, the database). Face channels would be `FloatCurve`s of FACS controls.

A take on its assembly's bones, as a `KeyframeSequence`'s, and an empty carrying its properties and the whole clip
stored (`roblox_sequence`'s equivalent). FBX curves hold cubic keys and tangents, so a writer could keep the keys, but
Blender bakes every frame on export (run, see Animations), so coming back it follows the `KeyframeSequence` rule: the
stored clip where the take still plays it, a fit otherwise (as `FloatCurve`s with linear or cubic keys). Face
`FloatCurve`s go to blend shape channels as `NumberPose`s do (built as slice 9's control bones). Needs `ValuesAndTimes`
decoded (done in slice 10). `CompositeValueCurve` and
`ValueCurve`, curves of a value that is no transform, stay generic: Blender's FBX carries no animated custom property.

#### As built (slice 9)

Face animation is built, against the design above: as control bones, not shape keys, as Blender's default export, which
writes every action as a take, writes no shape key animation (see The face, Blender). The face rig, `FaceControls` and
the FACS display aren't built; `CurveAnimation` is built in slice 10 (As built (slice 10)). Code: `src/sequence.rs`, `src/takes.rs`, `src/lib.rs`, `src/generic.rs`;
tests: `src/face_tests.rs`.

- **What a face value is.** A `NumberPose` is read where Roblox's own face clips put one (read: `MoodNeutral`, saved
  by Studio; its file isn't kept in the repo, see `tests/fixtures/README.md`): in a `Folder` named `FaceControls` under the `Head` `Pose`, under
  `HumanoidRootPart`, `LowerTorso` and `UpperTorso` poses, every body pose of `Weight` 0 and `Linear` `In`, each
  `NumberPose` named after a FACS control (a `Float32` property of `FaceControls` in the bundled database: `JawDrop`,
  `LeftEyeClosed`) with `Weight` 1, `Linear` `In` and a `Float64` `Value`. The sequence there is of `Core` priority
  and has an `AnimationRigData` child beside its keyframe, which stays a generic child; it is still a take, and comes
  back whole, through Blender too (`src/face_tests.rs`). Its
  `Value` is the control's value at that keyframe, its `EasingStyle` and `EasingDirection` the segment after it, as a
  `Pose`'s (assumed: Roblox's playback of a `NumberPose` isn't measured); its `Weight` is kept in the stored sequence
  and not shown. A control is neutral, 0, before its first key and held after its last. Anything else, a `NumberPose`
  elsewhere, of a name that is no FACS control or that clashes with a bone of the rig, two of one name in a keyframe,
  faces under poses of two bones in one armature, keeps its sequence generic with a warning, as before.
- **The control bones.** `tree_to_fbx` adds, under the bone of the pose that holds a sequence's faces (`Head`), a bone
  `FaceControls` half a stud along the head bone's Z, and under it a bone for each FACS control any sequence of the
  armature keys, in name order, a tenth of a stud apart along Z. Each carries `roblox_face_control` (a string, the
  control's name, `FaceControls` on the folder bone), so `fbx_to_tree` makes no `Bone` of them. In each take a control's
  value is its bone's move along its own X, in studs, from a rest of 0: frame 0 is 0 (Roblox's neutral), and the face's
  frames are the take's. A take that keys no face of a control holds its bone at rest.
- **Rest is not frame 0 for control bones.** The rule that a take's frame 0 is its rest doesn't apply to them: their
  rest along X is 0 whatever frame 0 says, and their rest is not claimed among the takes.
- **Coming back.** A take is unedited if its body plays its stored sequence, as slice 5 has it, and each control bone
  plays its face values, within the unedited level, with the bones of controls the sequence doesn't key and the
  `FaceControls` bone still. Unedited, the stored sequence comes back byte for byte. Edited, its face values are fitted
  as its joints are, in the same fit (`fit::fit`), each control a channel of one value, and come back as
  `NumberPose`s in a `FaceControls` Folder under the head's `Pose` at each keyframe the face keys, with the fit's
  easing and a weight of 1. A value past 0 or 1 is held there with a warning; a move other than along X is left out
  with a warning.
- **Blender's still bones.** With all actions on, Blender writes every bone in every take, and gives a bone an action
  doesn't key the scene's pose at its current frame, at every frame (run). So a control bone that holds still for a
  take's whole length, frame 0 included, is that, not the take's face: it is left out, and a control the stored sequence
  keyed that an edit holds still is warned of. The same goes for a body bone, which changes slice 5: of the takes that
  key a bone, those that move it give its rest before those that hold it still, and a warning that two takes put a bone
  at different rests is given only between takes that move it. A take is Blender's copy of another only where its
  other bones are still too.
- **A bone far from the origin.** Blender writes `Lcl` values as float32, so a bone many studs from the origin comes
  back off by more than the unedited level. A take plays its stored sequence for each bone within the larger of the
  unedited level and sixteen float32 steps of the bone's farthest coordinate (in the file's unit), which changes slice
  5's level for such bones only.
- **`to-fbx`** writes no face: it warns that a sequence's face values aren't written, and refuses a sequence that moves
  only its face.
- **Not built.** Shape keys showing a face, and the face rig (built in slice 11, As built (slice 11)). `CurveAnimation`,
  generic in this slice as `ValuesAndTimes` wasn't decoded, is built in slice 10 from curves saved in Studio.

**Run, Blender 5.3** (`src/face_tests.rs`, ignored): three takes, two with different faces and one of the body, came
back each with its own face, byte for byte, through Blender's default export and the Fixture's settings, from frame 0
and frame 10, and through two trips; a body take and a face take on a rig about 4,000 studs from the origin (3000, 1200, -2500) the same; two rigs
in a folder, each with its faces, the same with Blender's copies of each action on the other rig left out; and a face
key moved in Blender came back as a `NumberPose` of its new value.

#### As built (slice 10)

`CurveAnimation` is built, as the design above has it, with what Studio saved (read: `TestCurves`, a clip of each curve
class we made in Studio, and two clips the Animation Editor saved in our spare place, Studio checks 7; their files
aren't kept in the repo, their bytes are, see below), Roblox's documentation of the curve classes and keys (read) and
Studio's playback of probe curves (Studio checks 7). Code: `src/curves.rs` (the bytes, the layout, playback, Euler angles and the fits),
`src/takes.rs` (the take and the empty, as a `KeyframeSequence`'s), `src/takes/curve_refit.rs` (an edited take back into
curves); tests: `src/curves_tests.rs`, `src/curve_animation_tests.rs`.

- **`ValuesAndTimes`** (read: every curve `TestCurves` holds). A `FloatCurve`'s is, little-endian: a `u32` version, 2; a
  `u32` key count; for each key a byte of interpolation (0 `Constant`, 1 `Linear`, 2 `Cubic`, as
  `KeyInterpolationMode`), a byte of tangent flags (bit 0 `LeftTangent` set, bit 1 `RightTangent` set), and `f32` value,
  left tangent and right tangent; then a `u32` 1, a `u32` count and a `u32` time for each key, in ticks of 1/2400
  seconds. A tangent that isn't set is stored too, but not as 0 (corrected by Studio checks 7, which saw the editor's
  bytes): where the other tangent is set Studio stores a mirror of it, and where neither is, 0 on a `Cubic` key and the
  next segment's slope on a `Linear` one; Studio plays it as 0 whatever its bytes, so a tangent is read by its flag,
  never its bytes, and its bytes are kept. The empty curve is the 16 bytes `02000000 00000000 01000000 00000000`; the
  editor keeps each axis it doesn't key as one. A `RotationCurve`'s has version 1 and 25 bytes a key: a byte of its
  interpolation in bits 0 and 1 and its tangent flags above them (`0x04` `LeftTangent` set, `0x08` `RightTangent` set;
  corrected by Studio checks 7, where `GetKeys` agrees: a key of `0x09` has no left tangent and a right of 0), the
  rotation's quaternion as `f32` X, Y, Z, W, and `f32` left and right tangents, then the same times. The editor wrote
  `0x02` (a new track's `Cubic` key, no tangent set), `0x09`, `0x0a` and `0x0d`; keys made with Luau's
  `RotationCurveKey.new` have both set, `0x0c` to `0x0e`, which is all `TestCurves` held. `Vector3Curve` and
  `EulerRotationCurve` hold no keys of their own, only `FloatCurve`s `X`, `Y` and `Z`; `EulerRotationCurve` serialises
  `RotationOrder` (0, `XYZ`, in `TestCurves`; 3, `YXZ`, where the editor's order was set so). Read and written again,
  every curve Studio saved is byte for byte the same, and the unit tests hold their bytes. A version other than 2 (or
  1), a flag bit, an interpolation of 3, a rotation byte with bits above `0x0f`, a count past the bytes, bytes left over
  or times out of order are refused, never changed: the clip stays a generic empty, its bytes as they were, with a
  warning. A `MarkerCurve`'s `ValuesAndTimes` isn't decoded (Studio's: a `u32` 2, a count, each marker's value ended by
  a 0, then the times as above; the editor always writes one named `NamedKeyframeEvent`, empty where the clip it was
  made from had no named keyframe): it is kept in the stored clip byte for byte.
- **The layout** (confirmed on two clips the Animation Editor saved, Studio checks 7; `TestCurves` has no joints).
  Roblox's documentation says the folders mirror the rig's joints, each holding a `Vector3Curve` `Position` and an
  `EulerRotationCurve` or `RotationCurve` `Rotation`, and a face's curves are `FloatCurve`s named after `FaceControls`
  properties in a folder named after the `FaceControls`. Built: a `Folder` per joint named after the part the joint
  moves, nested as the bones are from the armature's root (the rule a `KeyframeSequence`'s poses follow), each with at
  most a `Position` and a `Rotation` and its child folders; a face is a `Folder` `FaceControls` of `FloatCurve`s named
  after FACS controls under a joint's folder, as a `NumberPose`'s; `MarkerCurve`s anywhere. A joint's position and
  rotation are its `Transform`, as a `Pose`'s `CFrame` is (confirmed: not its `C0`'s space). The editor's clips are so:
  a root folder `HumanoidRootPart` with no curves, `LowerTorso` in it and `UpperTorso` in that, a `Position` of three
  empty axes on a joint it only turns, the `FaceControls` folder inside the `Head` joint's folder, the `MarkerCurve`s at
  the clip's top, `Loop` false and `Action` priority. Every clip the editor saves also has an `AnimationRigData` at its
  top (named after the rig, `AERigAnimationRigData`), which is read past and kept in the stored clip, as a
  `KeyframeSequence`'s is, and a `CollectionService` tag (a time, `1797695059`), which comes back with the clip. Anything else under the clip, a folder matching no bone, a
  curve elsewhere, a clip whose curves have no key, keeps it a generic empty with a warning, as `TestCurves` is.
  Roblox's documentation also lets a clip's root folder match a sub-hierarchy of the rig (a root `UpperTorso`); that
  isn't built: such a clip is generic.
- **Playback** (read, the documentation of `FloatCurveKey`, `RotationCurveKey` and the Curve Editor; confirmed in
  Studio's playback, Studio checks 7: probe clips played with `Animator:StepAnimations` and read off the joints'
  `Transform`). A key's interpolation shapes the segment after it: `Constant` holds its value; `Linear` lerps (a
  rotation slerps); `Cubic` is a Hermite spline of the key's `RightTangent` and the next key's `LeftTangent`, a tangent
  that isn't set being 0 whatever its bytes (confirmed: a `Cubic` key whose right tangent isn't set played as 0 beside a
  next key's left of 3). Tangents are in value per second, scaled by the segment's length (confirmed: `Cubic` keys of 0
  two seconds apart, the first's right tangent 2, play 0.5625 at 0.5 seconds and 0.5 at 1, where a tangent per segment
  would give half). A curve holds its first key's value before it and its last's after it, and Euler angles are radians
  (both confirmed). A `RotationCurve`'s `Cubic` segment is the slerp eased by the Hermite spline from 0 to 1 with the
  keys' tangents (the editor's documentation: a quaternion curve's segment "always begins at 0 and ends at 1"), the
  tangents per second times the segment's length on that 0 to 1 easing (confirmed: identity to 90 degrees about Y over
  2 seconds is 67.5 degrees half way with a right tangent of 1, and -22.5 with the next key's left of 3). A slerp goes
  the shorter way round (confirmed: identity to 200 degrees is -80 half way, and 150 to -150 degrees passes 180); a
  fitted curve still keeps each key on the side of the one before, which plays the same. An `EulerRotationCurve`'s
  angles are turns about X, Y and Z composed in its `RotationOrder`; `XYZ` is Rx·Ry·Rz, as `CFrame.Angles`, and the
  other orders permute it as built (confirmed: all six, `XYZ` to `ZYX`, played as `CFrame.fromEulerAngles` with the
  order, within 3.1e-5); a channel with no keys is 0. A face curve's playback wasn't checked.
- **The take.** A clip laid out so is a take on its assembly's bones, as a `KeyframeSequence` is, played as its curves
  give it at each frame: frame 0 the rest, frame 1 the clip's time 0, at the lowest of 60, 120, 300 and 600 frames a
  second whose frames hold every key's tick (else 600, with a warning naming the tick: unedited the clip still comes
  back as stored, but an edited take is fitted on its frames, 4 ticks apart, so a key there can come back up to 3 ticks
  from where it was), or at the file's rate where other takes join at a higher one. A folder that is no joint of the
  rig, or nested otherwise than its joint's bone, keeps the clip generic with a warning naming the folder. A clip too
  long at that rate (`MAX_POSES`) stays a generic empty with a warning. Its face curves move control bones as
  slice 9 built. The take's half turn is the model's, as every take's is. The `CurveAnimation` is an empty carrying its
  properties and, in `roblox_sequence`, the whole clip as an `.rbxm`, its ids with it (the owner's decision: an
  animation instance keeps its ids); `roblox_nlerp` isn't written, as a curve clip slerps.
- **Coming back.** Unedited, the stored clip comes back byte for byte, as a `KeyframeSequence` does, by the same rule
  (each bone plays it within the unedited level, Blender's thinning, a bone's distance from the origin and its gimbal
  lock taken into account). Edited, it is decided curve by curve, never the whole clip: for each joint, each axis of its
  `Position` and each angle of its Euler `Rotation` keeps its stored curve where the take plays the stored value of that
  axis with the take's own for the rest, and only the others are fitted again; an Euler rotation's outer and inner
  angles are kept together where neither plays alone, as near the gimbal lock the two turn about one axis, and where the
  axes kept don't play together none is kept. Angles are solved nearest the stored ones and run on without jumps. A
  `RotationCurve` is kept or fitted whole. A fitted `FloatCurve` has `Linear` and `Cubic` keys (its tangents set on
  `Cubic` keys, and a tangent not set stored as Studio stores one: a mirror of the other where that is set, else the
  slope of its segment on a `Linear` key), a fitted `RotationCurve` slerped `Linear` keys with no tangent set (`0x01`),
  each within a quarter of the unedited level, on ticks of the take's frames. A curve fitted again is written
  into its own instance, which keeps its ids; a bone the clip has no joint for that the take moves gets a folder (and
  its parents' folders) with a `Position` and an `XYZ` `EulerRotationCurve` as needed. A face curve is kept where its
  control bone plays it, fitted again where it doesn't, and left out with a warning where the take no longer moves the
  control; a control the take moves that the clip has no curve of gets one. Markers, attributes and every other instance
  under the clip come back as stored.
- **Edits that are dropped warn**: a bone of the clip the take no longer has (its curves are kept as stored), a face
  curve left out, a fit that fails (the stored clip comes back whole), an edit Blender's thinning could have absorbed,
  and an edit within Blender's float32 noise near the gimbal lock (below), taken as noise as Conflicts has it for a
  model's turn: each warning names the take, the bone and how large an edit it can hide.
- **Gimbal lock in a take.** Blender exports a bone's turn as XYZ Euler angles worked out in float32, so a bone whose
  `Lcl Rotation` nears a Y of ±90 degrees comes back off by up to about a float32 step over the cosine of that Y (run: a
  chest 0.0001 radians off its lock, a Y of 89.9943 degrees in its `Lcl Rotation`, came back 0.00113 radians off through
  the Fixture's settings, eleven times the unedited level). This changes slice 5's level for every take,
  `KeyframeSequence`s too: a bone whose `Lcl Rotation` is plain XYZ Euler angles (no pre- or post-rotation, the
  order Blender reads) plays its stored clip within the unedited level plus `generic::euler_noise` of those angles'
  matrix, four float32 steps over that cosine, at most 0.001 radians, as Conflicts allows a model's turn. Where a bone
  plays only so, the take warns that an edit up to that size there can't be told from Blender's float32 noise (the
  tests' chest, 0.0003 radians off its lock, a Y of 89.98281 degrees: 0.063 degrees; an edit of 0.02 degrees comes back
  as stored with the warning, one of 0.08 is fitted, and 0.01 at the lock itself or 0.02 away from it is fitted). A
  clean trip of a pose this near the lock warns too, as it must: Blender's float32 Euler noise there, about 0.0006
  radians, is past the unedited level, so the allowance is needed and an edit as small can't be told from it (run: the
  tests' chest warns on every clean trip through Blender, at the default and the Fixture's settings, near and far). A
  pose within about 0.0001 radians of the lock in its `Lcl Rotation` (not at it) comes back past that and is fitted
  again.
- **Not built.** A root folder matching part of a rig (above), `to-fbx` of a curve clip (it takes a `KeyframeSequence`),
  and a `MarkerCurve` shown in Blender. `CompositeValueCurve` and `ValueCurve` stay generic, as the design says.

**Run, Blender 5.3** (`src/curve_animation_tests.rs`, ignored): an R15 with two curve clips (a waist with `Constant`,
`Linear` and `Cubic` position keys and an Euler rotation of `XYZ` and of `YXZ` order with `Cubic` and `Linear` angles, a
chest's `RotationCurve` of `Linear` and `Cubic` keys, a face control's curve and a `MarkerCurve`), a clip with its waist
at the gimbal lock and its chest beside it, both with position curves, and a `KeyframeSequence`, came back with each
clip byte for byte through Blender's default export and the Fixture's settings, from frame 0 and frame 10, through two
trips, at the origin and about 4,000 studs out (3000, 1200, -2500); waist position keys moved in Blender came back with
only the waist's position curves fitted again, through both settings; `TestCurves`' clip came back whole as a generic
empty.

**Run, Studio's own clips** (Studio checks 7; `src/curves_tests.rs`, `src/curve_animation_tests.rs`). The two clips the
Animation Editor saved (one of Euler angles, its waist in `YXZ`, a `Constant` key, a dragged tangent and an added
arm's track, one of quaternions), each with its `AnimationRigData`, markers, empty axes and tag, were refused before
(a rotation byte of `0x02` or `0x09`, then the `AnimationRigData`) and kept generic; now each is a take and comes back
byte for byte, and an edited one has only its edited curve fitted again, the rest, its rig data, markers and tag as
saved. The unit tests hold the bytes (our own clips, in our spare place); an ignored test reads the clips and the probe
curves from that place itself (`RBX_FBX_EDITOR_CLIP`, `checks3.rbxl`), the clips on the rig they were made on.


#### As built (slice 11)

The face rig is built, as the design's first part has it, from the FACS data's layout as the community's mesh format
specification gives it (read: the "Roblox mesh format" devforum post) and Roblox's "create basic heads" page (read).
Code: `src/facs.rs` (the data), `src/face_rig.rs` (the rig out), `src/takes/face_rig.rs` (the rig back), with
`src/mesh_file.rs`, `src/generic.rs` and `src/takes.rs`; tests: `src/face_rig_tests.rs`.

- **The FACS data** (read: the specification; checked on 125 of Roblox's own heads, 16 of 5.00 and 109 of 7.00, all
  decoding and written back byte for byte). Little-endian: a `u32` size of the bone names, a `u32` size of the control
  names, a `u64` size of the six matrices, `u32` sizes of the two- and three-pose correctives; the bone names and the
  control names, each ended by a 0; six matrices, move X, Y, Z and turn X, Y, Z, each a `u16` version, `u32` rows and
  `u32` columns, then for version 1 `f32` values and for version 2 an `f32` min and max and `u16` steps (a value is
  `min + step * (max - min) / 65535`, in `f32`); then a `u16` pair of controls for each two-pose corrective and a
  triple for each three-pose one. A row is a FACS bone and a column a pose: the controls, then the two-pose
  correctives, then the three-pose ones. A control's name is Roblox's abbreviation (`c_JD` for `JawDrop`, the 50 of
  `FaceControls`' properties); a corrective's is its controls' full names joined by `_`. A 5.00 file holds it after its
  subsets (its header's FACS format 1 and the data's size); a 6.00 or 7.00 file in a `FACS` chunk of version 1, after
  a `u32` of its size. Anything else is refused, never changed: a size that doesn't add up, an unended or empty name, a
  bone or control twice, an abbreviation that isn't one of the 50, a matrix not of the bones by the poses, a matrix
  version other than 1 or 2, a corrective of no control or of one twice, two correctives of the same controls (each
  would show the other), bytes left over. Refused data is kept while the mesh is unchanged, as before, and a head with
  it has no rig, which the export warns of.
- **A pose** (inferred from the specification and checked on Roblox's heads: `JawDrop` moves the lower mouth's bones,
  `LeftEyeClosed` the left eyelids). A pose moves each bone from its bind by the matrices' move, in studs in the bone's
  own frame, then turns it by the turn, in degrees, as `CFrame.fromEulerAnglesXYZ` (Rx·Ry·Rz). Weights add each pose's
  move and turn scaled by its weight, a corrective's weight the product of its controls'.
- **The rig.** The face bones are the head's skin's bones (slice 6), on the head's armature. A take named for the head
  (`Head`, or `Head#2` for the second part of the name when the name is taken) at 30 frames a second, or the file's
  rate: frame 0 every face bone at its bind, Roblox's neutral, and frame N the look of the Nth pose, in the data's
  order: a control's own, a corrective's the sum of the poses it shows (its controls and the correctives of some of
  them), which is what Roblox's importer reads a combination frame as. On the head's mesh node, `RootFaceJoint` names
  the first bone the face bones all hang from that is no face bone (`DynamicHead` in every head read), `Frame0` is
  `Neutral` (Studio's 3D Importer asks for it: "No frame was set to \"Neutral\" in animation.", Studio checks 7) and
  `Frame1` onwards each frame's pose. The take is one of a dynamic head's, so it is
  kept out of the takes matched to `KeyframeSequence`s, and Blender's copies of it on another armature are left out. Of
  several takes on the head's armature named as its rig, the rig is the first whose poses aren't the FACS data's (the
  edited one), else the one named as the rig itself, else the first by name (the order takes are read in), and the
  others are left out with a warning naming each and whether it was edited too: a posed head's user who keys an edit
  into a new action named for the rig has two, Blender's own action unedited and theirs. The data itself is `roblox_facs_data`
  (base64) on the mesh node, `roblox_facs_scale` the scale of the file's vertices on the part, and `roblox_face_rig`
  names the take, the root and the bones' nodes. A head whose data has no pose, or moves a bone its skin hasn't, has no
  rig, with a warning, and its data is kept, in a new mesh file too, there with the warning below (one of the 125, a
  7.00 head of 6 bones whose data moves 57, is so); the moves of a bone its skin hasn't aren't scaled to the part, as it
  has no axes to scale along. `FaceControls` is still a generic empty, its `InternalOverrideFACSData` generic.
- **Coming back.** A face bone whose every frame plays the pose stored (the take's level, Blender's thinning, Euler
  branches and gimbal noise and sixteen float32 steps of its distance, as a sequence's take) is unedited; a head whose
  face bones are all unedited, and whose mesh is unchanged, gives its FACS data back byte for byte in the file it had.
  Otherwise the poses are read against each bone's bind (its cluster's link), not frame 0, frame by frame and component
  by component: a move past the level along any axis is the edit along all three (an edit along one of the take's
  axes is spread over the bone's own, and far out a part of it can be under the level), and a turn past the level and
  the Euler noise is the edit, axis by axis where the angles can be split. A turn kept as stored only within the Euler
  noise, of a bone the take edits elsewhere, warns that an edit up to that size can't be told from Blender's float32
  noise, as a sequence's take does. A corrective's own values are its frame's look less the poses it shows, so an edited
  control whose corrective's frame is as it was makes the corrective take up the difference, and an edited corrective's
  frame changes only it. Values are written back in the matrix's range where they fit, each other step as it was; a
  matrix a value overflows is written as a raw (version 1) matrix of the values as Roblox read them. The new file is a
  5.00 file, slice 6's skin with the data, its moves in the part's units where the file is scaled to the part.
- **Warned of and left out**, the data as stored there: a face bone off its bind on frame 0; a bone the take moves that
  is no face bone (Blender's leaf bones, which have no `roblox_class`, aren't); a face bone moved after the last pose's
  frame; a take that ends before the last pose's frame; a face bone the take has lost; a face map (`Frame<N>`,
  `RootFaceJoint`, `Frame0`'s `Neutral` with them) edited, added to or emptied (the data names the poses, so the map is never read as attributes on a
  head with FACS data); a rig take that is gone, or that moves no bone though the poses move their bones. A head whose
  FACS data is at rest throughout (three of the 125, `RBX_FBX_MESHES`' 5.00 `5.mesh` and two 7.00 heads, every value
  about 1e-38) has a rig take that moves no bone, which is no take of an armature, and which Blender's export leaves out
  altogether: for such a head a still take or none is its take unedited, as an edit would have keyed a bone, with no
  warning, so a take of it deleted in Blender can't be told from a clean trip, and loses nothing. Blender imports no
  action for such a head at rest, so to edit its poses key them into a new action named `<armature>|<rig>`
  (`Avatar|StillHead` for a head `StillHead` on `Avatar`, the name the importer gives a rig's action) or `<rig>`, both
  read as the rig; a posed head's edit goes into the action Blender already imported (`Avatar|Head`), though one keyed
  into a new action so named is read too, as the edited one of the two (above). A take of any other action that moves a FACS head's face bones (a posed head's too; past the take's level for the
  bone, which grows with its distance from the origin, so Blender's float32 noise on a head far out moves none) is read
  as a sequence, with a
  warning naming the action to key it into, and the FACS data is as it was. A new mesh file's skin that has lost a FACS
  bone is warned of too; its data is still written, and Roblox doesn't play that bone's poses.
- **Not built.** `BlendShapeChannel`s showing a face (the design's second part): slice 9 animates a face with control
  bones, and Blender's default export writes no shape key animation, so shapes would be display only. A pose's weight
  is applied as built here, not checked against Roblox's own playback (a Studio check).
- **In Studio's 3D Importer** (Studio checks 7, the preview only). A real FACS head's file opens with the head's
  `FaceControls` built from its rig's take, with warnings only about the head's own data (a corrective missing the one
  it builds on, a control nearly neutral), now that the take's `AnimationLayer` has its empty block and 30 frames a
  second is `TimeMode` 6 (Animations, As built (slice 5)) and `Frame0` is `Neutral`. Before, it found no timeline. The
  neck's bone is a `LimbNode` named `Head` too, as the mesh is, and the importer lists two `Head` items; that doesn't
  block `FaceControls`.
- **Known gap: no face pose plays in Studio.** The importer makes no `Bone` instances from the face skeleton, so a
  `FaceControls` value moves nothing. In the file the skeleton hangs off a `Head` `LimbNode` beside the head's mesh;
  whether the importer wants it under one armature with the mesh, as a Roblox or Blender export puts it, or other rig
  settings, isn't known yet, and needs a check in the importer's preview.
- **A bone's name.** A skin's bone named as Blender would rename a second of its name (Roblox's heads have
  `LeftUpperCenterEyelid.001` beside `LeftUpperCenterEyelid`) keeps its name coming back, where before the number was
  taken off and the skin read as changed.
- **A record far from the origin.** A skin's record is the one stored within the turn Blender's float32 rebuild of its
  own bone allows (a float32 step of its place over its own length, up to 0.01 radians, as a bone's rest has had since
  slice 5, and its own Euler noise, not its ancestors'), past the 0.0001 it had: a real head's eyelid bones about 6,000
  studs out came back turned about 0.002 radians, which read the skin as changed and wrote a new file. A record kept
  only within that allowance warns that an edit up to its size can't be told from Blender's float32 noise, so a clean
  trip of such a skin that far out warns, as it must (a bind turned 0.0005 radians there is kept, with the warning, and
  0.005 is the edit's).

**Run, Blender 5.3** (`src/face_rig_tests.rs`, ignored): a head of three face bones, four controls and three
correctives (quantized matrices and a raw one), beside a `KeyframeSequence` and alone, came back with its mesh file
unchanged and its FACS data byte for byte through Blender's default export and the Fixture's settings, from frame 0
and frame 10, through two trips, at the origin and about 6,000 studs out (5000, 50, 3500); an eye turned 2 degrees on
its pose's frame in Blender came back as that pose's turn, every other pose's steps as they were, through both
settings. Roblox's own heads (`RBX_FBX_MESHES`' 5.00 files and `RBX_FBX_FACS_HEADS`, a folder of 7.00 heads): every
one's data read and written byte for byte, every one with a rig coming back unchanged without Blender, and the first
and largest of each version through Blender as the synthetic head was. Not run: a head that went through rbx-fbx
imported into Studio (a Studio check).

#### What was run, and what wasn't

Blender 5.3.1, `--background --factory-startup --disable-autoexec --python-exit-code 1`, on scratch files only;
exported with `use_custom_props`, `add_leaf_bones` off and `bake_anim` on, imported with `use_custom_props`.

- **Lights** (two trips): point, spot (70 degrees, blend 0.25, turned) and sun: type, energy, colour, shadow, spot size
  and blend, place, direction and object custom properties the same. Area (size 2): a point light came back, size gone.
- **Camera** (two trips): lens, sensor width and height, clip start and end, place, direction and object custom
  properties the same; `sensor_fit` `VERTICAL` came back `AUTO`.
- **Shape keys**: as The face says.

Read in `io_scene_fbx` (5.3): `blen_read_light` (types 0 to 2 only; `Intensity` / 100; `OuterAngle`, `InnerAngle`;
`CastShadows`), `fbx_data_light_elements` (`DecayStart` fixed at 25, `CastLight` always true, no lamp data custom
properties), `blen_read_camera` (reads `FocalLength`, `FilmWidth`, `FilmHeight`, `NearPlane`, `FarPlane`, ortho and
depth of field; ignores `FieldOfView*`; leaves `sensor_fit`), `MAT_CONVERT_LIGHT` and `MAT_CONVERT_CAMERA` (FBX lights
down -Y, cameras down +X), and the importer's animated properties (transforms, `DeformPercent`, `FocalLength`, focus
distance; no custom properties).

**Run on rbx-fbx's own files** (slices 7 and 8, Blender 5.3.1): as As built (slice 7) and As built (slice 8) say. **Not run**: a real Roblox layered accessory's cages, a real Roblox dynamic head
through Blender, and every Studio check (light placement in a part, `WrapLayer`'s inner and outer properties,
`SpecialMesh`'s scale, `CurveAnimation`'s layout on a clip saved from the Animation Editor and Roblox's playback of
its curves, `JointOffset`). Read in Studio's saves: `TestCurves`, a `CurveAnimation` of each curve class we made, for
`ValuesAndTimes` (As built (slice 10)).

### Assets of every class

The database has 66 `Content` and 14 `ContentId` properties. By class:

| Asked for as a file | Properties |
|---|---|
| a mesh | `MeshPart.MeshContent`; a published union's `PartOperation.AssetId`, its `SolidModel` (not built; a union with its solved shape in `SolidMeshHolder` needs none); `FileMesh.MeshContent` (`SpecialMesh` of `MeshType` `FileMesh`), `CharacterMesh.MeshContent`; `BaseWrap.CageMeshContent` and `WrapLayer.ReferenceMeshContent` |
| an image | `MeshPart.TextureContent` (where it has no `SurfaceAppearance`); `SurfaceAppearance`'s five maps; `Decal`'s and `Texture`'s four; `MaterialVariant`'s and `TerrainDetail`'s five; `Shirt.ShirtTemplateContent`, `Pants.PantsTemplateContent`, `ShirtGraphic.TextureContent`, where the clothing has a body to wear it; `ParticleEmitter`, `Beam`, `Trail` `TextureContent`; `FileMesh.TextureContent`; `CharacterMesh.BaseTextureContent` and `OverlayTextureContent` |

Built in slices 3, 4, 7 and 8: every row but a published union's `SolidModel`. An instance asks only where it
has its native form: a `SurfaceAppearance` on a `MeshPart`, clothing with a body, a `Decal`, `Texture` or file mesh on
a part, a `CharacterMesh` anywhere, a wrap on a part. A `Content` paired with an older id asks for the older id's URI where it holds none of its own.

Not asked for, generic URIs only, each for its reason:

- **No place in a 3D scene**: GUI images (`ImageLabel`, `ImageButton`, `ImageHandleAdornment` `ImageContent`,
  `HoverImageContent`, `PressedImageContent`; `ScrollingFrame`'s three; `AdGui.FallbackImageContent`;
  `ScreenshotHud.CameraButtonIconContent`), cursors (`ClickDetector`, `DragDetector`, `UIDragDetector`, `Mouse`,
  `UserInputService`), `BackpackItem.TextureContent` (a tool's icon), and `Sky`'s eight images (a sky is the place's,
  not a model's).
- **Not an image or a mesh**: `Animation.AnimationContent` (decision, the owner's: an `Animation` keeps its id and
  isn't fetched as a take), `Sound.AudioContent`,
  `AudioPlayer.AudioContent`, `VideoFrame.VideoContent`, `VideoPlayer.VideoContent`, `PackageLink.PackageContent`,
  `BaseScript.LinkedSource` and `ModuleScript.LinkedSource`.
- **Layered clothing's other ids**: `WrapTextureTransfer.ReferenceCageMeshContent`, and the ids
  `BaseWrap.HSRAssetId`, `BaseWrap.TemporaryCageMeshId`, `WrapLayer.TemporaryReferenceId` (see Open questions); and a
  wrap's cages where it isn't on a part.
- **Packs and legacy ids**: `Decal`, `MaterialVariant`, `SurfaceAppearance` and `TerrainDetail` `TexturePack`, and
  `FloorWire.Texture`. The four older ids serialised beside a `Content` of the same image aren't asked for either; they
  go with it (see Paired ids).

### Mesh files

The library reads a Roblox `.mesh` file of each version Roblox has written, 1.00 to 7.00, and only its first level of
detail: the faces from its first level offset to its second, or every face where it has fewer than two offsets or
they mark none (a 7.00 file of no levels has the offsets `0, 0`). Run on every mesh in a Studio cache (10,625 files
Roblox served: 8,649 of 7.00, 1,339 of 4.01, 457 of 2.00, 71 of 1.00, 42 of 3.00, 24 each of 3.01 and 4.00, 16 of
5.00, none of 6.00): each read, but for three 2.00 files whose every vertex is NaN, which have nothing to draw.

| Version | Read by | Holds |
|---|---|---|
| 1.00, 1.01 | `rbx_mesh` | text: three vertices a face; 1.00 is twice the size, which `rbx_mesh` halves |
| 2.00 | `rbx_mesh` | 36- or 40-byte vertices (the colour in the 40) and faces |
| 3.00, 3.01 | `rbx_mesh` | 2.00's, and level offsets |
| 4.00, 4.01 | `rbx_mesh` | 40-byte vertices, faces, level offsets, and bones and weights (a skin) |
| 5.00 | `rbx_mesh` | 4.00's, and FACS data |
| 6.00 | the library | chunks of an 8-byte name, a version and a size: `COREMESH` 1, the vertices and faces as 2.00 has them; `LODS` 1, the level offsets; `SKINNING`, `FACS`, `HSRAVIS` |
| 7.00 | the library, `draco-core` | 6.00's chunks, `COREMESH` 2 a Draco bitstream (Draco 2.2, sequentially encoded, in every file Roblox served), and `LODMETA` and `UVDERIV` |

`rbx_mesh` (`krakow10/rbx_mesh`) is the maintained reader of 1.00 to 5.00, and reads neither 6.00 nor 7.00; no crate
reads those, so the library reads their chunks itself, a format of Roblox's own, not generic infrastructure. A 7.00
core mesh's Draco bitstream is decoded by `draco-core` (`Filyus/draco-rust`), a maintained, pure Rust Draco decoder
that matches Google's C++ Draco 1.5.9. Its attributes by unique id, as Roblox's community specification of the format
lists them and every file read has them: 0 the position (`Position`, three float32s), 1 the normal (a `Generic` of
three float32s), 2 the UV (`TexCoord`, two float32s), 3 the tangent (a `Generic` of four bytes) and 4 the colour
(`Color`, four bytes). A 7.00 file's UV is taken to run down from the top of the texture, as 2.00's does; no document
says so (see Open questions). A `SKINNING` chunk, or a 4.00 or 5.00 file's bones, is the mesh's skin (see Skinned
meshes); a 5.00 file's FACS section or a `FACS` chunk is its FACS data (see The face, As built (slice 11)), and the
other chunks (`HSRAVIS`,
`LODMETA`, `UVDERIV`) aren't read. No 6.00 file was found to read; it is
tested on files made to its layout.

Old files hold values that aren't numbers: a face of the first level with a NaN vertex is left out with a warning (as
Roblox can't draw it), a NaN normal is the face's own and a NaN UV is 0. A vertex no face of the first level uses isn't
checked, as other levels' vertices can be NaN. A file of another version, or one that doesn't read, is warned of and
its part is a placeholder.

## Assets and ids

The library never uploads and never downloads.

**Out.** The library lists the assets the native forms need (Assets of every class): each entry is a mesh or an image,
keyed by its URI or, for a union, by the instance, with the instances and properties that use it. The caller (asphalt,
a Studio plugin) fetches what it can and hands the library the bytes. A mesh is a Roblox `.mesh` file; an image is a
PNG, JPEG, TGA or BMP, embedded as it is given.

A property whose asset the caller gave is held by the native form, the file in the FBX. Its URI moves from the
property to `roblox_ids` on the node, a list of `property;URI` items, which the library only reports and never puts
back; an image's item has a third field, the SHA-256 of its bytes as embedded, in hex, by which it is told unchanged
coming back (a mesh is told by its hash, see Mesh hashes). A property whose asset the caller didn't give stays a
generic property with its URI, and a warning names it, as does a mesh file the library can't read (see Mesh files).
An asset the caller gave that no native form holds is warned of and left out.

**Paired ids.** Four `Content`s are serialised beside an older id of the same image in 728: `Shirt.ShirtTemplate`
beside `ShirtTemplateContent`, `Pants.PantsTemplate` beside `PantsTemplateContent`, `ShirtGraphic.Graphic` beside
`TextureContent`, and `CharacterMesh.OverlayTextureId`, an `Int64`, beside `OverlayTextureContent`. Both hold the same
asset, and 741 migrates each older one into its `Content`. The older one goes with its `Content` wherever the
`Content` goes: where the native form holds the image, both URIs move into `roblox_ids` and both come back empty;
`Tree::set_content` on the `Content` sets the older one to the same asset (an `Int64` to the number of an
`rbxassetid://`, 0 for any other URI); where the image was removed in Blender, both come back empty. So no older id
names an image that was replaced. The pairs are those a later database migrates; the library lists them for each
database version it has, and a reader whose database migrates the older one has no pair to keep, as the migration
already gives the `Content` its value (see Database versions).

Images are embedded in the FBX, in the `Video` node's `Content`. Decision: the FBX moves and imports as one file;
Blender imports an embedded image packed and exports it embedded again with `embed_textures`, byte for byte, and a file
beside the FBX would carry a path, which Blender writes absolute (`FileName` and `Path`, the user's folder in each)
as well as relative, even for an embedded image (run). The library writes neither, only a `RelativeFilename` of the
image's name. Coming back, it never reads `FileName` or `Path`, and never puts them in a `Tree`, a warning or
`files.json`, so no user's folder leaves the FBX through it. An image given is embedded once, however many channels and
instances use it, in a file named after its first user's id and property and its kind (`40.ColorMapContent.png`); an
image given that is no PNG, JPEG, TGA or BMP by its header (read with `imagesize`) keeps its URI, warned of. Coming
back, it reads an image from `Content`, or else from
`RelativeFilename` beside the FBX (Blender's export without `embed_textures` puts
them in `<file>.fbm/`), which the library lists for the caller to read. Two `Video`s of one file, which Blender writes
when one image is on two channels, share the bytes of whichever has them.

**In.** For each asset the FBX holds, the library writes a file and leaves the property empty: a `.mesh` for each
`MeshPart`, each part that comes back as one and each `SpecialMesh` card (version 2.00, as today, or 4.00 for a skin),
and each image as its bytes. Files are named after the instance's id and the property (`12.MeshContent.mesh`,
`40.ColorMapContent.png`, the extension the image's kind by its header, else its `RelativeFilename`'s). An image the
FBX names that neither its `Content` nor the files beside it hold keeps the URI `roblox_ids` held for it, and its
paired older id, unchecked, with a warning to export with Embed Textures; with nothing held, its property is left empty,
warned of. Blender's default export (no `embed_textures`) writes no bytes for an image it imported embedded, as it holds
it packed, and with `path_mode` `COPY` copies only images that are files on disk into `<file>.fbm/` (run, slice 4's
review); so an export without Embed Textures keeps every image it didn't change, by its URI. Of a `RelativeFilename`,
which Blender can write absolute, only the file name is read, listed and warned of, so no user's folder leaves the FBX;
the command line reads each beside the FBX or in its `<name>.fbm/`. For each file the library reports the instance, the property, the URI `roblox_ids` held for
it, if any, and whether it is unchanged: a mesh whose hash is the one written out (see Mesh hashes), an image whose
SHA-256 is the one in `roblox_ids`. A mesh's file is the 2.00 file of the node's geometry, unchanged or not: the FBX
doesn't hold the caller's file, and the caller keeps the URI of an unchanged one. Blender keeps an embedded image's bytes (see The Blender round trip), so an image
not touched there is unchanged. The caller fills every empty property: the URI it had where the file is unchanged, as
asphalt keys its uploads by what a file holds, or a new upload's. The library fills none, so the caller decides every
id.

So each content property comes back one of three ways:

| In the FBX | Comes back |
|---|---|
| a file on the native form | empty, the file and the old URI reported |
| a generic URI (never supplied) | that URI |
| neither (the image or mesh removed in Blender) | empty, no file |
| an image the FBX names without its bytes, its URI in `roblox_ids` (an export without Embed Textures) | that URI, unchecked, no file |

A placeholder mesh (`roblox_placeholder`) whose hash is the one written out is the library's box: its geometry is
ignored and it keeps its generic `MeshContent`, so a mesh the caller didn't supply comes back as it was. One whose hash
changed was modelled over in Blender, and is a new mesh, as an edited `MeshPart`'s is: a `.mesh` file, `MeshContent`
empty, the generic URI reported as the file's previous one, `InitialSize` the new bounds and no physics data, with a
warning that the edit replaces a mesh the FBX never held. Decision: the edit is the only geometry the file has for the
part, and dropping it, warned of or not, would lose work; the caller, told the old URI, can still keep it.

**Mesh hashes.** A mesh made from the caller's file isn't the `.mesh` the library writes back, so the caller can't
tell by its bytes that it is the same. The library writes, on each mesh node, `roblox_mesh_hash`: the SHA-256 of the
`.mesh` it would build from the node's geometry, its positions scaled on each axis to fit a box of 1 stud centred on
the origin, an axis with no extent (a card, a flat plane) left at 0, so that resizing a part in Blender isn't a new
mesh. The `.mesh` hashed has each face's own normal, not the node's normals: Blender may write normals back other than
it read them, and an edit that only changes normals is no new shape. Decision, from building slice 2: the hash is of the
shape, and a hash that changed through a round trip would report an untouched mesh as edited. Coming back, a mesh
whose hash is the same is reported unchanged, and keeps its `InitialSize` and physics data. The library writes every
vertex as a double that is exactly a float32, which Blender keeps (its meshes are float32): in the probes below,
Blender exported the geometry it had imported with every array the same, and in slice 2 every generated mesh of the R15
and the parts model came back through Blender with its hash.

## API

The library's functions for the tree, beside today's (`fbx_to_keyframe_sequence`, `keyframe_sequence_to_fbx`,
`fbx_to_model`). Built in slices 1 to 5 as below, in `src/tree.rs`; slice 5 changes no signature.
From slice 3, `assets_needed` lists each
`MeshPart`'s mesh, `tree_to_fbx` holds the mesh files it is handed, and `Tree::files` holds a `MeshContent` `.mesh` for
each `MeshPart` whose node is a mesh of the tree's own: one from a mesh file, unchanged or not, one whose
`roblox_class` was deleted in Blender, and a placeholder modelled over. From slice 4, `assets_needed` also lists each
file mesh's mesh and each image a material holds (see Assets of every class), `tree_to_fbx` embeds the images it is
handed, `fbx_to_tree` reads the files `fbx_files_needed` names (a `Video`'s `RelativeFilename` that no `Video` of the
file holds the bytes of), and `Tree::files` holds an image file for each image the FBX holds. `Assets` is a public
tuple struct with `new`. `set_content` knows the pairs of 728's database: `Shirt.ShirtTemplate`,
`Pants.PantsTemplate`, `ShirtGraphic.Graphic` and `CharacterMesh.OverlayTextureId`. Four functions the command line
needed are added beside the design's: `read_model_file`, `check_mesh`, `check_image` and `Tree::path`.

```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AssetKey { Uri(String), Instance(Ref) }
pub enum AssetKind { Mesh, Image }

pub struct AssetRequest {
    pub key: AssetKey,
    pub kind: AssetKind,
    /// Each instance and property that uses it.
    pub users: Vec<(Ref, String)>,
}

/// The assets the native forms of the tree under `roots` need.
pub fn assets_needed(dom: &WeakDom, roots: &[Ref]) -> Vec<AssetRequest>;

/// The bytes the caller has, by key. A key it leaves out is warned of and kept as a URI.
/// A `HashMap`: `rbx_types::Ref` has no order. The FBX doesn't depend on the map's order.
pub struct Assets(HashMap<AssetKey, Vec<u8>>);

/// A binary FBX of the tree under `roots`.
pub fn tree_to_fbx(dom: &WeakDom, roots: &[Ref], assets: &Assets) -> Result<Vec<u8>, Error>;

/// How `tree_to_fbx_with` writes a tree; the default is `tree_to_fbx`'s.
#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Each union whose shape reads written as a `MeshPart` of it (see Unions, As built).
    pub unions_as_mesh_parts: bool,
}

/// A binary FBX of the tree under `roots`, written as `options` say.
pub fn tree_to_fbx_with(dom: &WeakDom, roots: &[Ref], assets: &Assets, options: &ExportOptions)
    -> Result<Vec<u8>, Error>;

/// A model file, `.rbxm` or `.rbxmx`, read with the bundled database, as `tree_to_fbx` writes with it.
pub fn read_model_file(data: &[u8]) -> Result<WeakDom, Error>;

/// Whether the library reads a `.mesh` file (see Mesh files); the error says why not.
pub fn check_mesh(bytes: &[u8]) -> Result<(), Error>;

/// The extension of an image the library embeds, `png`, `jpg`, `tga` or `bmp`, by its header.
pub fn check_image(bytes: &[u8]) -> Result<&'static str, Error>;

/// Every mesh node of an FBX, in its order, for a caller to check the names of the `MeshPart`s
/// Roblox's 3D importer makes of them are unique.
pub fn fbx_mesh_nodes(fbx: &[u8]) -> Result<Vec<MeshNode>, Error>;

pub struct MeshNode {
    /// Its name as the file has it (Blender's `.001` and 63-byte cut included).
    pub name: String,
    /// Whether Roblox's importer takes it as a cage, its name ending `_InnerCage` or `_OuterCage`, not a
    /// `MeshPart`. A `WrapDeformer`'s `_Cage` isn't one, and nor is a cage Blender numbered (`_OuterCage.001`).
    pub is_cage: bool,
}

/// The files an FBX names beside it (`RelativeFilename` with no `Content`), for the caller to read.
pub fn fbx_files_needed(fbx: &[u8]) -> Result<Vec<String>, Error>;

/// The tree an FBX holds, with the files beside it that `fbx_files_needed` named. `name` names
/// the root of a file of today, which has no `roblox_class` (see below).
pub fn fbx_to_tree(fbx: &[u8], beside: &BTreeMap<String, Vec<u8>>, name: &str) -> Result<Tree, Error>;

pub struct Tree { /* the WeakDom and its roots */ }

pub struct TreeFile {
    pub name: String,
    /// The FBX node that holds it, its name as the file has it (Blender's `.001` and 63-byte cut
    /// included): the name Roblox's FBX importer gives the `MeshPart` of a mesh node.
    pub node: String,
    pub bytes: Vec<u8>,
    pub instance: Ref,
    pub property: String,
    /// The URI `roblox_ids` held for it.
    pub previous: Option<String>,
    /// A mesh whose hash is the one written out, or an image whose SHA-256 is the one in
    /// `roblox_ids`. Always false in a file of today.
    pub is_unchanged: bool,
}

pub struct UnresolvedRef { pub instance: Ref, pub property: String, pub reference: String }

impl Tree {
    pub fn dom(&self) -> &WeakDom;
    pub fn dom_mut(&mut self) -> &mut WeakDom;
    pub fn roots(&self) -> &[Ref];
    pub fn files(&self) -> &[TreeFile];
    pub fn unresolved(&self) -> &[UnresolvedRef];
    /// The unions whose operands were edited in Blender, for Roblox to solve again (see Unions). Not built.
    pub fn unsolved(&self) -> &[Ref];
    /// Sets a content property the library left empty, as `Model::set_mesh_id` does today,
    /// and the older id paired with it (see Paired ids).
    pub fn set_content(&mut self, instance: Ref, property: &str, uri: &str);
    /// An instance's path from the top of the tree, as an outside Ref is written (see Refs).
    pub fn path(&self, instance: Ref) -> String;
    pub fn to_rbxm(&self) -> Result<Vec<u8>, Error>;
}
```

A file of today, with no node that has `roblox_class`, converts as today (see Animations): `fbx_to_tree` gives the
tree `fbx_to_model(fbx, name)` builds where the file has a mesh, its one root the `Model`, its parts' `.mesh` files its
`files` (each `MeshContent`, with no previous URI), and its takes ignored, as `to-model` ignores them; and where it has
none, the `KeyframeSequence` `fbx_to_keyframe_sequence(fbx, name)` builds, as its one root. Decision: a caller needn't
know which kind of file it was handed, and a file of today means what it meant.

Warnings go to `log`, as today. The command line has two commands, built in slice 3 (`src/tree_commands.rs`):

```sh
rbx-fbx export model.rbxm -o model.fbx --assets cache       # cache/<id>.mesh, <id>.png by asset id
rbx-fbx export model.rbxm --list-assets                      # the URIs it would ask for, one a line
rbx-fbx import model.fbx -o model.rbxm --files files        # files/<id>.<property>.<ext>, ids left empty
```

`export` reads each asset the tree asks for from `--assets`, `<id>.mesh` for a mesh and `<id>.png`, `.jpg`, `.tga` or
`.bmp` for an image (slice 4), by the asset id its URI names (`rbxassetid://<id>`, or a `roblox.com` asset URL with
`id=<id>`), and downloads one that isn't there with the user's own Open Cloud API key, saving it there: an image under
the extension of its kind, and a download that is no image (`check_image`) as `<id>.bin`, so it isn't downloaded
again. Decision: `--list-assets` prints the URIs, not ids, since a URI such as
`rbxasset://` names no id; a URI with no id is warned of and its part is a placeholder. The command line never relies
on a Studio plugin or Studio's saved login. The key is `--api-key`, or else the environment variable
`RBX_FBX_API_KEY`, which keeps it out of the command line; it is never printed, and isn't read through `clap`'s `env`,
which could show it in `--help`. It needs legacy-asset manage, as asphalt's does to download, and access to the asset.
A download goes through Roblox's asset delivery API as asphalt's does: `GET
https://apis.roblox.com/asset-delivery-api/v1/assetId/<id>` with the key in `x-api-key`, no redirect followed, so the key
reaches no other host; the JSON answer's `location`, which must be https, is fetched without the key, with a time limit
on each read rather than on the whole file, so a large mesh on a slow link still arrives. A 429 is waited out (its
`retry-after`, at most a minute, or a backoff) up to four tries. The log never holds the key: ureq-proto writes every
byte of a request out at trace, so the command line's logger drops each trace record of ureq's, whatever `RUST_LOG`
asks for (ureq's debug records leave the key out). A 401 or 403 says the key can't download it, a 404 that Roblox has no such asset, and a
file the library can't read (`check_mesh`) is kept in the cache, so that it isn't downloaded again; each of these, and
every mesh left undownloaded for want of a key, is warned of with its URI, and its part is a placeholder; an image left
out the same way keeps its URI. The HTTP
client (`ureq`) and `serde_json` are behind the `cli` feature: the library downloads nothing.

`import` reads the files `fbx_files_needed` names beside the FBX, each kept to a plain path under its folder (an
absolute path or one with `..` is warned of and not read), writes the `.rbxm` and, into `--files` (the output's name
with `.files` without it), each file of `Tree::files` and a `files.json` for a tool such as asphalt to fill the ids from:

```json
{
  "files": [
    {
      "file": "12.MeshContent.mesh",
      "instance": "/Watch/WristDial",
      "property": "MeshContent",
      "node": "WristDial",
      "previous": "rbxassetid://1234",
      "is_unchanged": true
    }
  ],
  "unresolved": [{ "instance": "/Watch/Weld", "property": "Part1", "reference": "/Workspace/Map/Floor" }]
}
```

`instance` is `Tree::path`, `previous` is null for a file with no URI before it, and `unresolved` lists
`Tree::unresolved`.

## The Blender round trip

Blender 5.3.1, run headless (`--background --factory-startup --disable-autoexec --python-exit-code 1`) on scratch
files, importing and exporting with `use_custom_props` on. **Run** marks what was run and checked; **read** what was
read in the importer and exporter's code (`io_scene_fbx`, `export_fbx_bin.py`'s `fbx_data_element_custom_properties`
and `import_fbx.py`'s `blen_read_custom_properties`) and not run.

**Names.**

- Run: two FBX objects of one name import as `AAAA` and `AAAA.001`; two bones of one name in an armature are `Handle`
  and `Handle.001`.
- Run: an object's name holds up to 255 bytes in Blender (a 300-byte name was cut to 255), but the FBX importer cuts a
  name past 63 bytes to 55 bytes, `_` and seven hex digits of its SHA-1: a 70-byte name came back as 63 bytes, and 40
  `é`s (80 bytes) as 27 of them and `_bf062a6`. The exporter writes the whole name.
- Run: a bone's name is cut to 63 bytes in Blender itself.
- Run: a custom property's name is at most 63 bytes; a longer one can't be set.

**Ids.**

- Run: duplicating an object (Shift+D) gives the copy the original's custom properties (`roblox_id` included) and its
  mesh data's (`roblox_mesh_hash` included), on a copy of the data; a linked duplicate (Alt+D) copies the object's and
  shares the data. The copies are named `.001` and `.002`.
- Run: Shift+D on a cube `Door` whose mesh data is `Door` (the duplicate operator alone, not moved) gives `Door.001` at
  the original's place, its mesh data `Door.001`; renamed `Alpha`, the copy sorts before `Door`. Renamed back to
  `Door`, the copy is the one Blender names `Door.001`. Duplicated and moved, the copy is off the original's place.
- Run: a cube `Door` with mesh data `#12`, duplicated and the copy renamed `Alpha`, exports geometries `#12` and
  `#12.001`, which import as the two objects' mesh data. With a Bevel modifier on the original (and so the copy), the
  export applies it and writes `#12.002` and `#12.003`.

**Custom property values**, each through an export, an import, an export and an import:

- Run: a `KString` of 200,000 bytes came back the same twice, and one of 5,400,000 bytes (a script of 600,000 lines)
  once. NUL, tab, newline and UTF-8 came back. Read: the importer decodes a `KString` as UTF-8 with replacement.
- Run: an `int` of 2,147,483,647 came back; an integer past 32 bits can't be set. A `double` of 0.12345678901234566
  came back to the last digit.
- Run: a bool is written as an `int`, 0 or 1, and comes back as an integer.
- Run: an array of three floats is a `Vector`, and so is one with the Color subtype. An array of two, four or twelve is
  written as a `KString` of Python's text of it (`"[1.0, 2.0]"`). An array of three integers stops the exporter
  (`AssertionError`). A group is written as the text of a Python object, and bytes as Python's `b'...'`.
- Read: the importer reads `Vector2D`, `Vector4`, `ColorRGBA`, `ColorRGB`, `Float`, `Bool` and `Enum` too, but the
  exporter writes them back as the text of an array, a `Vector`, a `double`, an `int` and an `int` or string. So no
  type but the four of Custom property types survives.
- Run: custom properties on an object, a pose bone, a bone (its edit-bone properties), a mesh's data and a material
  come back.

**Materials and images**, a Principled BSDF with an image on Base Color (and its alpha on Alpha), Roughness, Metallic
and, through a Normal Map node, Normal:

- Run: exported with `embed_textures` and without (`path_mode` `COPY`), each channel's image is on the same input after
  the import, and after another export and import: Roughness on `ShininessExponent` and Metallic on `ReflectionFactor`,
  with no inversion between, Base Color on `DiffuseColor`, the alpha on `TransparencyFactor`, the normal map on
  `NormalMap`. The roughness, metallic and normal images come in as Non-Color.
- Run: embedded, each image is packed on import and its bytes are the same after an export with `embed_textures`.
  Without it, Blender copies the images to `<file>.fbm/` and writes their absolute `FileName` and a `RelativeFilename`.
- Run: the alpha comes back as a second image node of the same file, which the next export writes as a second `Video`
  with no `Content` of its own.
- Not run: the emission channel, and whether Roblox's normal maps are in Blender's tangent convention (both are taken
  to be OpenGL's, +Y).

**Skins.**

- Run: a cylinder of 16 vertices skinned to two bones with weights between 0.3 and 0.7, exported (`add_leaf_bones`
  off), imported, exported and imported: the file has a `Skin`, a `Cluster` per bone with `Indexes`, `Weights`,
  `Transform` and `TransformLink`, and a `BindPose`, both times; every weight above 0 came back exactly, the mesh kept
  its armature modifier and parent, and a pose bone's `roblox_class` came back. A weight of 0 isn't written.
- Run: an armature of three bones in a chain and a box of 20 vertices skinned to the second and third, posed 60 degrees
  at the second. Parented to the armature object, the mesh's vertices moved once, within 0.000001 studs of where the
  bone's turn puts them; parented to the second bone (Blender's bone parent) as well, they moved twice, up to 2.0 studs
  off. Each exported: Blender wrote the mesh at the scene root in the first case and under the bone's `LimbNode` in the
  second, its `Lcl` values its place in the world in both. Imported, each was parented to the armature object with an
  armature modifier, at rest where it was and posed 60 degrees within 0.000001 studs of moving once. So was the second
  file edited (with `fbx2json.py` and `json2fbx.py`) to hang the mesh from the armature's `Null`, its `Lcl` the
  identity.
- Run: the same armature, the mesh parented to the armature object, exported posed 30 degrees: imported, the bone
  rests where it rested before (the bind), its pose 30 degrees, the mesh where it was exported; with the pose cleared,
  the mesh is at its bind.

**Geometry and animation.**

- Run: a plane and a cube exported, imported and exported again have the same `Vertices`, `PolygonVertexIndex`,
  normals and UVs, every array.
- Run: two actions on an armature, exported with `bake_anim_use_all_actions`, are two takes, `Rig|run` and `Rig|walk`,
  which import as actions `Rig|Rig|run` and `Rig|Rig|walk` and export again as `Rig|Rig|Rig|run`: the name grows by the
  object's name at each import and each export.
- Run: on an armature `Hero_Character_Rig`, actions `Run#12` and `Combo%237` through four exports and imports. The
  importer cuts the take's name, before it adds the object's, where it is past 63 bytes (`import_fbx.py`'s
  `validate_blend_names`): `Combo%237` was cut on the second import and `Run#12` on the third, each to
  `Hero_Character_Rig|Hero_Character_Rig|Hero_Character_Rig|Hero_Character_Ri_` and a hash, with a new hash each trip
  after. A replay of that rule in Python gave every take and action name Blender gave, hashes included.
- Run: with `add_leaf_bones` on (the default), each export adds a leaf bone to each bone without children (`Child_end`,
  then `Child_end_end`). A leaf bone carries no mesh and is ignored, as today.
- Run (slice 5): an R15 with four `KeyframeSequence`s, two of one name, as takes through two trips with the bake
  settings of [`conversion.md`](conversion.md)'s Fixture and `bake_anim_use_all_actions`: each action imported as `R15|<take>` and the takes exported as
  `R15|R15|<take>`, `R15|R15|R15|R15|<take>` after the second, as the replay gives, and every sequence came back byte
  for byte. One through Blender's default export came back whole too, and so did the game's clips (see Animations, As
  built). A key moved in one action came back as a new fit
  of that take with its marker and named keyframe, the others whole; an action renamed `Strut` was matched by play, and
  renamed and edited, as the one left, gave its sequence its name.
- Run (slice 5): with `bake_anim_use_all_actions`, Blender exports each action on every armature whose bones its curves
  name (`export_fbx_bin.py`'s `find_validate_action_slot`): two R15s in a folder, `R15` with Walk and Bend and `Other`
  with Idle, came back as six takes, `R15|R15|Walk` and its copy `Other|R15|Walk` among them. The copies are left out
  (see Animations, As built) and the folder came back whole, at the Fixture's bake settings and at Blender's default.
- Not run: how far Blender moves a transform through a trip (it keeps object transforms in float32), and whether an
  FBX the library writes, rather than Blender, comes back with its geometry arrays the same.

**Unions** (operands as hidden meshes under a union's mesh, not built):

- Run: hidden child objects (`hide_viewport`) came back hidden, under the same parent, at the same place, with their
  custom properties, through two trips.

**Clothing** (materials with images on body meshes, `embed_textures` and `use_custom_props` on, two trips):

- Run: a material's custom properties came back, and so did an image's, which the exporter writes on the image's
  `Video` as `A+U` properties.
- Run: a material in a slot no face uses came back, with its image and its custom properties.
- Run: an image's alpha into Alpha came back linked by the importer.
- Run: a Mix node into Base Color lost its image; a UV Map node was lost, the image falling back to the first UVs; an
  image on a channel of the FBX's own was dropped; of two images on `DiffuseColor`, the last came back.
- Run: the exported `Video` holds an absolute `Path` as well as `FileName`, both with the user's folder, beside its
  `RelativeFilename`, for an embedded image too.
- Run: each trip adds another copy of an image, named `.001` on (`ShirtTemplate.002` after the first import, `.004` after the second); harmless, as
  the library reads an image from its `Video`'s `Content`, not by its name.

**What survives, by layer.**

| | Survives | Doesn't |
|---|---|---|
| Generic | every value, as the four types; names through `roblox_name`; ids, copied by a duplicate and so deduplicated | a property's or an attribute's name past 63 bytes (hence `roblox_attributes`); a type Blender has but doesn't write back |
| Native | geometry, transforms, bone rests, skin weights above 0, the images on five channels, takes | take names (prefixed each trip and cut past 63 bytes, hence the matching under Animations), leaf bones (added, ignored) |

## Conflicts

After an edit in Blender the native form and the generic value of a property can disagree. Two values agree when they
are within float32 noise: a place when each coordinate is within four float32 steps at the size of the largest
coordinate of the two places and of the places of the FBX ancestors it was worked out through (a place under one far
from the origin is as noisy as that one, even where it is near the origin itself), or sixteen steps where a bone is
among those ancestors (Blender rebuilds a bone from its head, tail and roll in float32: a jointed part 6.6 studs out
came back 2.5e-6 studs off its joint, about five steps, run in slice 2), and never less than 0.00001 studs; a turn
within 0.000005 radians (the exact level of [`conversion.md`](conversion.md), Thinning keys), or more near Blender's
gimbal lock (below), and any other number
within four float32 steps of the larger of the two, and never less than 0.00001 either. Where they agree the generic
value is written, so a tree that only passed through Blender comes back with the values it had, not Blender's float
noise. A value of several parts is decided part by part: each coordinate of a place's position, its turn, each axis of
a size and each channel of a colour that agrees keeps its generic value exactly, and only what disagrees takes the
native form's, so a part moved or scaled along one axis in Blender keeps the others as they were stored, not Blender's
noise in them. That holds wherever a place or a size is written native: a part's `CFrame` and `Size`, an `Attachment`'s
or a `Bone`'s `CFrame`, a `Model`'s `WorldPivotData`, and a joint's `C0` and `C1` (each against its own stored value,
on the part it is stored on). Where they don't agree, the rule for the property decides:

**The floor.** A float32 step shrinks with the value, so four steps at the origin are a few times 1e-45 and a root part
at (0, 0, 0) or (-0.0, 0.0, -0.0), as Omni Forge's forms stand, came back off by about 1e-21 studs from Blender's matrix
products and was taken as moved (run: an assembly of a `Motor6D` and a `Motor` from a root at the origin and at -0.0,
twice through Blender, came back with every part's `CFrame` replaced by Blender's noise). Decision: a coordinate or a
size within 0.00001 studs of its generic value agrees whatever its size. The figure is 5.5 times the 0.0000018 studs one
trip moved a frame by (see Animations, and [`conversion.md`](conversion.md), `to-fbx` measured), above the 0.0000025
studs of a jointed part 6.6 studs out and the sixteen steps allowed under a bone at that size (about 0.0000076), and a
fifth of the unedited level of animations (0.00005 studs), so an edit Blender shows, a thousandth of a stud or more,
still wins. Turns have no such problem at the origin: their 0.000005 radians is a fixed angle, not a multiple of a step.

**Gimbal lock.** Blender holds an object's turn as XYZ Euler angles in float32, and near gimbal lock, where the Y angle
nears ±90 degrees and its cosine `cy` (the length of the node's local X column's first two elements over its whole)
nears 0, the X and Z angles it works out from a matrix lose precision as a float32 step over `cy`: cinder's `Lava.106`,
a quarter turn and 0.58 degrees off it (`cy` 0.0101), came back turned 0.000019 radians, and parts a hundredth of a
degree off a quarter turn (`cy` 0.00017) 0.0008 radians (run: every quarter turn of a part, off it by 0, 0.01, 0.58
and 3 degrees about each axis, measured up to 1.6 steps over `cy`). Decision: a turn agrees within four float32 steps
over `cy` of the node's own FBX turn or any of its FBX ancestors', where that is more than 0.000005 radians, and never
more than 0.001 radians, so an edit near the lock that is smaller than that is taken as noise, and a node with a `cy`
under that comes back turned by Blender's noise. A `cy` under 16 steps is the lock itself, where Blender works the
angles out another way and keeps them (a plain quarter turn came back within 0.0000006 radians), and allows nothing
more. A take's bone plays its stored clip within the same allowance of its `Lcl Rotation` over the unedited level
(see Curve animations, As built (slice 10)).

**A bone's rest far from the origin.** Blender rebuilds a bone from its head and tail, each in float32 in its armature's
space, so far from the origin a bone that isn't along the armature's axes comes back turned by up to a float32 step of
its place over its length: the R15 exported on frame 10 5000 studs out, its bones resting at the pose, came back from a
second trip with `LowerTorso` turned 0.000035 radians, past the 0.000005 a turn allows, and with its parts and
attachments read as moved; speed's tail, bones about 0.2 studs long, came back with `JointCover20` and `JointCover21`
turned 0.0011 radians. Decision: a turn under a bone also agrees within a float32 step of the largest coordinate of the
bone's place over the bone's length as Blender's importer makes it (the mean distance to the bones under it, else its
parent bone's length, else 1, and at least 0.01 studs), never more than 0.01 radians, the most of the node's and its
FBX ancestors' as with gimbal lock. At the origin that is nothing; 5000 studs out it is 0.0024 radians (0.14 degrees) on
a bone 0.2 studs long and 0.0005 radians on one a stud long, so a rest edit smaller than that on such a bone so far out
is taken as noise, as Blender itself can't hold it. A bone's subtree inherits its turn allowance: a near-zero-length
bone far out (at the 0.01-stud floor) lets its whole subtree turn by up to 0.35 degrees at 1000 studs, and up to the
0.01-radian cap further out. It holds for every place compared so: a part's `CFrame`, an
`Attachment`'s or `Bone`'s, a joint's `C0` and `C1`, and a `Model`'s pivot. Nothing else
scales a tolerance by a value: Conflicts' other numbers are fixed (`compare`'s 0.001 studs, 0.1 degrees and 0.000001,
the clip levels), the mesh hash is of the float32 values themselves with no tolerance (an axis with no extent is left
at 0 in it), and the check that a transform is the one written (`SAME_TRANSFORM`) is 0.0001 of the larger of the value
and 1.

| Property | Native form | Wins |
|---|---|---|
| `Name` | the node's name | the node's, unless it is one Blender made of `roblox_name`; a joint's is always `roblox_name` (see Names) |
| `ClassName` | the node's kind | `roblox_class`; a class whose native form isn't the node's kind (`Attachment` on a mesh, `MeshPart` on an empty) is an error |
| `Parent` | the FBX parent | `roblox_parent` where it resolves and makes no circle |
| a part's `CFrame`, an `Attachment`'s `CFrame`, a `Model`'s `WorldPivotData` | the node's transform (a part's mesh's, centred on its bounds) | native; but a jointed part whose mesh is still where its generic joint puts it on the part it hangs from is placed by that part: generic where that part's is, else that part's `CFrame` times the generic offset between them, so a part moved in Blender moves what is jointed to it without float noise in their offsets |
| a joint's `C0`, `C1` where native wins | the bone's rest, or the meshes' places | a `Motor6D`: `Part0` the part the bone hangs from, `Part1` the one it carries, `C0` and `C1` the bone's rest on each, each side whose part is the generic one and whose rest still agrees with its generic frame keeping that; a warning names the joints. Blender exports a posed armature with the pose as the bones' rest, and the file can't tell that from a rest edited in Blender, so an export made posed bakes the pose into `C0` (`C1` unchanged where only the bone turned) and moves the parts. Decision: that is the only way a posed look survives into Roblox, as a joint's `Transform` isn't saved; to keep the rest, export at rest. On a rig with takes a bone a take keys rests at the takes' frame 0 whatever its pose (see Animations, As built): there a pose belongs in a take, and a pose on a bone no take keys is read so, as an edit; a weld: its `C1` kept and `C0` worked out from the meshes; a mesh under a mesh with no weld empty for them: a new `Weld` under the moved part, `C1` the identity |
| a `Bone`'s `CFrame` | the bone's `Lcl` values | native, except where they are its bind, the bind is still the record stored, and the generic value isn't, as an export with the armature at rest writes: then generic |
| a part's `Size` | the mesh's bounds | native |
| `MeshPart.InitialSize` and the physics data | the mesh | generic while `roblox_mesh_hash` matches; otherwise the new mesh's bounds and no physics data |
| a joint's `Part0`, `Part1`, `C0`, `C1` (`Motor6D` and the welds) | the bone or the mesh's parent, and the place it gives | generic where the native form joins the same two parts, either way round, a welded group counting as one part (as `rig.rs` moves one, so a `Motor6D` whose `Part0` is welded to the part whose bone its bone hangs from still joins the same two), and `C0` times `C1` inverted agrees, and for a skinned part's joint, whose bone carries no mesh, the bone is where `C1` puts it on `Part1` too; the `Part1` of a skinned part's joint is generic; native otherwise |
| an `AnimationConstraint`'s attachments' `CFrame`s | the bone's rest, and their empties | generic where the parts are as the generic attachments put them on each other (and, for a skinned part's joint, the bone is at `Attachment1`); otherwise each attachment whose empty disagrees with the bone is the bone's rest on its part, by the rule of a `Motor6D`'s `C0` and `C1`, with a warning where the empty itself was moved; the parts are always the attachments' parents |
| a part's `Color`, `Transparency` | its look's `DiffuseColor`, `TransparencyFactor` | native |
| content (`MeshContent`, `TextureContent`, maps) | the files | see Assets and ids, In |
| `SurfaceAppearance.AlphaMode` | the alpha connection | generic: only `Transparency` has a form |
| `Part.Shape` | the geometry | generic; the geometry is ignored |
| a union's solved shape | the union's mesh | generic: the edit is dropped with a warning (see Unions) |
| a union's operands (not built) | the operand nodes | native where any reads back other than its stored instance (place or `Size` past the noise, any other property or its look at all), and the union flagged for re-solving; generic otherwise |
| clothing's template | the image on its material | see Assets and ids, In; the faces' slots mean nothing |
| a `KeyframeSequence`'s keyframes | the take | the stored sequence where the take still plays it, the take otherwise |
| a `KeyframeSequence`'s face values (`NumberPose`s) | the take's face control bones' moves along X | with the keyframes: the stored sequence where the take still plays its face too, the take otherwise |
| `Loop`, `Priority` of a `KeyframeSequence` | `roblox_looped`, `roblox_priority` on the armature | the `KeyframeSequence` empty's |
| everything else | none | generic |

## What can't round-trip

Each is a warning unless it says otherwise, and the converter carries on.

- **A union's solved shape edited in Blender.** Dropped; the union comes back from its stored bytes. Export with
  `--unions-as-meshparts` to edit its shape as a `MeshPart`'s (see Unions).
- **Clothing's faces.** Which faces use which clothing slot isn't read back; the layers are what Roblox draws.
- **A part's shape, or a card, edited in Blender.** The geometry of a `Part`, `WedgePart`, `CornerWedgePart`,
  `TrussPart` or card is ignored; a changed hash is warned of.
- **A skinned vertex of more than four bones**, and FACS data that doesn't decode once its mesh is edited.
- **A skinned mesh written as a new file** (slice 6): only its first level of detail, the vertices no face of it
  uses left out, and its `HSRAVIS`, `LODMETA` and `UVDERIV` chunks dropped, as the file is a 4.00 one (5.00 with FACS
  data). Not warned of.
- **An edited animation.** It is fitted again, and its `Keyframe`s' and `Pose`s' attributes are lost.
- **A `KeyframeSequence` that can't be a take** (no bone, a weight other than 0 and 1, a `NumberPose` outside a
  `FaceControls` Folder under a pose or of a name that is no FACS control): generic empties, which Blender can't play.
- **A face value moved in Blender other than along its control bone's X**, or past 0 or 1: the rest of the move is
  left out, and the value held between 0 and 1 (see The face, As built (slice 9)).
- **A Ref to a node deleted in Blender, or outside the tree.** Left empty and reported.
- **A node moved in Blender that has `roblox_parent`.** The instance stays where `roblox_parent` says; delete
  `roblox_parent` to move it.
- **A duplicate made in Blender** loses `UniqueId` and `HistoryId` (see Ids). Where the order there picks the copy
  to keep the id, the original loses them instead, and Refs go to the copy; the warning names both.
- **An integer past 32 bits** (`Int64`, `SecurityCapabilities`) is text in Blender, not a number.
- **A `Tags` of one empty tag** is the empty string, and comes back as no tags.
- **Classes Blender could show that aren't native yet**: GUIs stay generic empties, as does every class
  [`classes.md`](classes.md) lists as generic only.
- **A string edited in Blender**: Blender's custom property panel edits a string on one line, so a script's `Source` is
  carried but not edited there (not tried).
- **A property the reader's database removed or stopped serialising** since the writer's: left out (see Database
  versions).
- **A `Variant` after `rbx_types` 3.1.0.** An error that names the type.

## Changes to the rules today

Each applies to an FBX with a node that has `roblox_class`; an FBX with none converts as today.

- **A property the conversion sets.** `to-model` refuses a custom property named after a property it sets itself
  (`CFrame`, `Size`, `Part0` and the like), one scripts can't write, and a deprecated one. The generic layer writes all
  of them, so the reader accepts every property the writer's database or its own serialises, migrating or leaving out
  one its own no longer serialises (see Database versions), and one the native form also holds is checked against it,
  the native form winning where they disagree (see Conflicts). Only a custom property added in Blender, named after a
  property the reader's database has for the class and serialises in neither database, is still an error.
- **`Color` against the material.** Today a `Color` custom property is taken over the material's `DiffuseColor`. Here
  the material wins where they disagree, as it is what Blender edits.
- **A `Vector3` property.** `to-model` turns one into Roblox's axes, as a direction. The generic layer writes values in
  Roblox's own axes and the reader takes them so: a `Size`-like vector turned would come back with `x` negated. No
  `Vector3` property of the classes `to-model` makes could be set before, so no file changes.
- **The top empty's properties.** Today a property on the empty at the top that only a `MeshPart` has is every part's
  (the game's watch sets `CanCollide`, `CanQuery`, `CanTouch`, `Massless`, `CastShadow` and `Material` once so). With
  `roblox_class` on the top empty that is off: its custom properties are its own, so a `Model`'s attribute named
  `Color` or `Transparency` isn't every part's colour. A file without `roblox_class` keeps the rule.
- **Takes.** `to-model` ignores an animation in the file today. Here each take is a `KeyframeSequence`, and Blender's
  exporter has `bake_anim` on by default, so a model exported with an action on its armature gains one.
- **Clip settings.** A `KeyframeSequence` empty's `Loop`, `Priority`, `roblox_nlerp` and `roblox_held` are its take's;
  `roblox_looped` and `roblox_priority` on the armature stay the settings of a take with no empty, `Loop` missing still
  false there (a `KeyframeSequence`'s own default is true, so its empty always has `Loop`).
- **Skinned meshes.** Refused by `to-model` today, and still; the tree reads a skin (see Skinned meshes), built in
  slice 6.
- **`to-fbx`'s half turn.** Decision (the owner's), built in slice 5: `to-fbx` turns Roblox's world half a turn about
  Y into the file, as `to-model` and the tree export do, so a clip's rig and a model face the same way in Blender,
  Roblox's front (-Z) on Blender's front view (-Y): imported into Blender, each bone of a clip's R15 and of the R15's
  tree file has its head at the same place against the root's (run; without the turn the left hand was on -X in the
  clip and +X in the model). What it changes: the bytes `to-fbx` writes, as a root bone's rest and its curves, which
  are in the file's world, turn half a turn about the file's Y; a bone under another is in its parent's frame, and its
  rest and curves don't change. A pose is a bone's motion against its own rest, so the clip a file plays doesn't
  change: on the game's 53 clips `to-fbx` takes, the files before and after differ only in the root bone's
  `Lcl Rotation` (no clip keys the root), and `fbx_to_keyframe_sequence` gives byte-identical sequences from both; the
  game's clips themselves, baked by Blender and not by `to-fbx`, convert byte for byte as before (run). A rig exported
  by `to-fbx` and built again by `to-model` no longer comes back turned half a turn (inferred, not run). The tests that
  compare poses (`to_fbx_tests.rs`, the round trips) are unchanged; [`conversion.md`](conversion.md)'s `to-fbx`
  measured says which of its numbers were measured before the turn, and its Units and axes no longer leave the turn
  out.

## Slices

The design is built in slices, each one useful alone and tested before the next.

1. **The generic layer.** Built. Tree to FBX to tree, every instance an empty at its place (see Places); all 41 encodings,
   names, ids, order, parents, tags, attributes, unknown properties, the database stamp and `roblox_schema`, read
   against another version's database as well: 728's and 741's `rbx_reflection_database` can't be linked into one
   build (3.0.0 and 3.0.1 are semver-compatible), so the test loads 741's `database.msgpack` as a fixture and hands it
   to the library's reader in place of the bundled 728 one; `assets_needed` returns nothing yet. Tested by a mixed
   `.rbxm` (a `Model` with parts of each shape, a `MeshPart`, an `Attachment`, a `Script` with a long `Source`, a
   `Humanoid`, an `ObjectValue` pointing in and one pointing out, attributes of every type, tags with commas and spaces,
   two siblings of one name, a name past 63 bytes) through a headless Blender 5.3 import and export, coming back the
   same instance for instance and property for property. The fixture is `tests/fixtures/mixed.rbxm`, from
   `examples/make_mixed_tree.rs`; the Blender test is ignored by default and needs Blender at `BLENDER` or on the
   `PATH`. A mesh's geometry name, the second way Ids keeps an id, has no mesh to apply to until slice 2.
2. **Parts and joints without assets.** Built (`src/native.rs`, the walk and the joints both ways; `src/shapes.rs`,
   the generated meshes and the mesh hash, with RustCrypto's `sha2`). Generated meshes for the shape classes, the welds,
   `Motor6D` and `AnimationConstraint` bones and armatures, `MeshPart`s as placeholders, mesh hashes, the geometry's
   name in Ids, and a mesh made a `MeshPart` in Blender coming back with its `.mesh` file. Tested
   (`src/parts_tests.rs`) on each shape's mesh (bounds, closed and facing out, normals), the walk (an R15 without a
   `PrimaryPart` roots at `HumanoidRootPart`; a reversed joint, a second one and a circle stay generic; a weld either
   way), and tree to FBX to tree on `rigs/R15.rbxmx`, on a model of every shape and every weld class with a `Motor6D`
   from a welded part, a `Weld` with a `C1`, an `AnimationConstraint`, a `MeshPart` and a `Tool`, and on the model
   `to-model` builds from `tests/fixtures/rigged_watch.fbx`; that FBX read as a tree gives the `Motor6D`s `to-model`
   does. Through headless Blender 5.3 (ignored tests): the R15 and the model twice through, a waist bone posed (the
   parts above the waist move and the rest don't), a part moved, a bone renamed, `roblox_class` deleted on a `Part`,
   and a copy left in place giving up the id by its geometry's name. A file without `roblox_class` (`to-model`'s, a
   clip) converts as before: omni-forge's `watch.fbx` gives a byte-identical `.rbxm` and `.mesh` files.
3. **Assets.** Built (`src/mesh_file.rs`, the mesh files; `src/native.rs` and `src/generic.rs`, the meshes both ways).
   `assets_needed`, `MeshPart` meshes from `.mesh` files of 1.00 to 7.00 (see Mesh
   files), mesh hashes taken with UVs, `roblox_ids`, the files coming back, unchanged or not, and the command line's
   `export` and `import` (`src/main.rs`, `src/tree_commands.rs`, `src/delivery.rs`). Tested (`src/mesh_file_tests.rs`,
   `src/assets_tests.rs`, the command line's own tests and `tests/cli.rs`) on a file made to
   each version's layout, 7.00's with `draco-core`'s encoder, and (ignored, with `RBX_FBX_MESHES`) every mesh of a
   Studio cache; on a model of the watch's meshes, a 7.00 mesh two parts share, a part with no file and one with a
   file that doesn't read, tree to FBX to tree, unchanged and with a vertex moved; and through headless Blender 5.3
   (ignored), twice, with a real mesh of each version Roblox served added, every mesh unchanged and its URI back, and
   with a vertex moved in Blender, that mesh a new file; and the command line against a fetcher put in its place (a
   key missing, 403, 404, a version it can't read) and its download against a local server, never Roblox. Images (`TextureContent` and the rest) are slice 4's.
4. **Materials and images.** Built (`src/looks.rs`, the plan of each instance's form, the materials, textures and
   videos, and the looks and images coming back; `src/cards.rs`, the cards' geometry; `src/scene.rs`, the FBX's
   materials and their images read; `imagesize`, an image's kind by its header). Looks, one per part,
   `SurfaceAppearance`s on `MeshPart`s, clothing on the body parts it covers with the top layer on the faces, cards
   for `Decal`, `Texture`, `MaterialVariant`, `TerrainDetail`, `ParticleEmitter`, `Beam`, `Trail` and file meshes, the
   images given embedded with their SHA-256 in `roblox_ids` and paired ids moving with them, and the command line's
   `export` reading and downloading images as it does meshes. `CharacterMesh` moved to slice 7, as its card needs the
   R6 part its `BodyPart` names. Tested (`src/looks_tests.rs`, the command line's own tests) on a part's colour and
   transparency, each `SurfaceAppearance` map on its channel and its alpha, a map not given, a replaced image and a
   removed one, an R15 with a `Humanoid` wearing a `Shirt`, `Pants` and a `ShirtGraphic` (slots, faces, paired ids),
   clothing with no body, each card, a file mesh given, edited and not given, images read from beside the FBX, and the
   command line against a fetcher put in its place and a local server, never Roblox; and through headless Blender 5.3
   (ignored, `embed_textures` and `path_mode` `COPY`): a part's colour and `Material`, a `SurfaceAppearance`'s five
   maps unchanged, the R15 coming back with all three clothes, a Base Color image replaced in Blender a new file with
   its old URI and a normal map's image deleted staying deleted through a second trip, and the cards; Blender's
   default export keeping every image's URI, and an export with `path_mode` `COPY` read from its `.fbm` folder. Images are
   generated PNGs, as Studio's cache on this machine held none. omni-forge's `watch.fbx` still gives a byte-identical `.rbxm`
   and `.mesh` files.
5. **Animations.** Built (`src/takes.rs`, the takes both ways; `src/export.rs`, the clip rules' checks, frames and
   curves shared with `to-fbx`; `src/scene.rs`, one take of a file read; `src/rig.rs`, the half turn). Takes on the
   tree's armatures, the stored sequence, the matching of takes and `to-fbx`'s half turn (see Changes to the rules
   today), as Animations says, with what it says under As built. Tested (`src/takes_tests.rs`) on the names (escaping,
   the cut form, the id after `#` only of digits, the replay of Blender's naming against the names Blender gave), each
   step of the matching made the only one that can match (by id, two sequences of one name that play the same; through
   Blender's naming, two edited takes whose names Blender cut; by play, takes renamed; by name, edited takes on another
   armature's name; the last one, renamed and edited), takes and empties left over, a sequence that can't be a take,
   the stored sequence given back byte for byte against a new fit with its markers and named keyframes, Blender's
   copies of a take on a second rig left out (edited too) and a take of the same name that moves the rig otherwise
   kept, frames thinned as Blender's default bake thins them against a key moved, and round trips of an R15 with four
   sequences, two of one name, tree to FBX to tree (`compare_models` and exactly); and through headless Blender 5.3
   (ignored), as The Blender round trip says, two animated rigs, a game clip through Blender's default bake (with
   `RBX_FBX_CLIP`), an animated rig exported on frame 10 (the Fixture's settings and the default ones) and with a rest
   edited in edit mode, and a clip from `to-fbx` and its model imported with each bone's head in the same place against
   the root; a rig whose bones' static values are a frame of a take, and a take made in Blender that starts posed beside
   a matched one, come back at the matched take's rest. omni-forge's 57 clips convert to byte-identical
   `KeyframeSequence`s and its `watch.fbx` gives a byte-identical `.rbxm` and `.mesh` files, `to-model` and `import`.
6. **Skins.** Built (`src/skins.rs`, the skin both ways; `src/native.rs`, `Bone`s and skinned parts on the armature;
   `src/mesh_file.rs`, a file's skin, 4.00 to 7.00; `src/mesh.rs`, a skinned 4.00 file), as Skinned meshes says, with
   what it says under As built. Tested (`src/skins_tests.rs`, `src/mesh_file_tests.rs`) on a body of a root part, two
   skinned `MeshPart`s on `Motor6D`s, a tail of two `Bone`s posed off their records, a bone of the skin's own and a part
   welded to a skinned one: tree to FBX to tree exactly, each skin's weights as given; weights edited and a bone moved
   by hand, and the waist's bone, so its `C0` and `C1` move and its records with it; a take on its `Bone`s and waist; a
   skinned 4.00 file, a 7.00 `SKINNING` chunk and a strip of 30 faces on 60 bones read back as written; and through
   headless Blender 5.3 (ignored), the body twice through, with its take at the default export and the Fixture's, on
   frame 0 and on frame 10 and with the armature at rest, a bone moved in edit mode, the waist's bone moved in edit
   mode, with and without its take, on frame 10, and three vertices repainted, and with `RBX_FBX_MESHES` Roblox's
   skinned 4.00, 4.01, 5.00 and 7.00 files, each on a part of its own, unchanged. Imported into Blender, a vertex on
   joints' bones only is where it was within 0.000001 studs. Not tested on an R15 body Roblox made (none in the cache
   was a whole one) or in Studio. omni-forge's 57 clips convert to byte-identical `KeyframeSequence`s and its
   `watch.fbx` gives a byte-identical `.rbxm` and `.mesh` files, `to-model` and `import`.
7. **Lights, the camera, the mesh classes, ribbons and `CharacterMesh`.** Built (`src/lights.rs`, lights and the camera;
   `src/cards.rs`, the primitives, ribbons and `CharacterMesh`; `src/shapes.rs`, the prism and the pyramid;
   `src/scene.rs`, the `NodeAttribute`s read), as Planned forms says, with what it says under As built (slice 7).
   `PointLight`, `SpotLight` and `SurfaceLight` (a spot at its face's centre, as Blender imports an area light as a point;
   `Range` and `Enabled` generic); `Camera` (`FieldOfView` as `FocalLength` over `FilmHeight`, `sensor_fit` coming back
   changed); `SpecialMesh`'s primitive types, `BlockMesh` and `CylinderMesh` (the part's own box hidden); `Beam` and
   `Trail` as ribbons between their attachments; `CharacterMesh` on the R6 part its `BodyPart` names. Tested
   (`src/lights_tests.rs`, `src/generated_tests.rs`) on a model of a block with each light, an attachment's light and a
   camera, and one of each `MeshType`, a `BlockMesh`, a `CylinderMesh`, a beam and trail between two parts, a beam with
   no attachments and an R6 character with a `CharacterMesh`: tree to FBX to tree exactly; each light's colour,
   brightness, shadows and cone, a camera's lens and place, a light turned to another face and one moved, a primitive's
   scale and offset and a ribbon's widths edited; and through headless Blender 5.3 (ignored), each model through
   unedited, a light's colour, brightness, cone and shadows, a camera's lens and place, a primitive's object scale and a
   ribbon's first ring edited. omni-forge's 57 clips convert to byte-identical `KeyframeSequence`s and its `watch.fbx`
   gives a byte-identical `.rbxm` and `.mesh` files, `to-model` and `import`.
8. **Layered clothing's cages.** Built: `WrapLayer`, `WrapTarget` and `WrapDeformer` on a part, each cage a mesh
   `<part>_InnerCage`, `<part>_OuterCage` or `<part>_Cage` under its wrap's empty at its origin, written visible, as
   Planned forms says with what As built (slice 8) says (`src/cages.rs`). Tested: unit tests (`src/cages_tests.rs`) of
   a body with a `WrapTarget`, a skinned accessory with a `WrapLayer` and a part with a `WrapDeformer`, near and far,
   through unedited exactly (the files, their corners and `compare_models`), the torso scaled from its `InitialSize`,
   the FBX's layout and `assets_needed`, a cage vertex and a UV edited, a vertex of the scaled torso's cage edited, a
   cage moved and turned per component, a cage file not given, a cage moved off its wrap, the torso and the cape
   scaled uniformly and along one axis, a wrap with a child written unscaled, and a wrap's empty scaled itself (its
   scale dropped with a warning); and through headless Blender 5.3
   (ignored), the unedited trip at the default and the Fixture's settings, at frame 0 and 10, near and far, a cage
   vertex moved in Blender, the clothing's skinned mesh unchanged, a point of the scaled torso's cage moved in the
   world, the cages hidden with `H` while their parts move, and the torso and the cape scaled uniformly and along one
   axis. `rbx-fbx export` says a missing cage file keeps
   its URI. omni-forge's
   57 clips convert to byte-identical `KeyframeSequence`s and its `watch.fbx` gives a byte-identical `.rbxm` and
   `.mesh` files, `to-model` and `import`.
9. **The face and curve animations.** Face animation built: `NumberPose` as control bones in the sequence's take (see
   The face, As built (slice 9)). Not built: `FaceControls` with the head's FACS data as face bones and a pose a frame
   as Roblox's head importer reads them, and shape keys showing a face (slice 11 builds the first). Tested in
   `src/face_tests.rs`, and through Blender (ignored).
10. **Curve animations.** Built (`src/curves.rs`, `ValuesAndTimes`, the layout, playback and fits; `src/takes.rs` and
   `src/takes/curve_refit.rs`, the take both ways): `CurveAnimation` with its `FloatCurve`, `Vector3Curve`,
   `EulerRotationCurve`, `RotationCurve` and `MarkerCurve` as a take and a stored clip, an edit fitted again curve by
   curve (see Curve animations, As built (slice 10)); a bone's gimbal lock in every take's level. Tested in
   `src/curves_tests.rs` (Studio's bytes both ways) and `src/curve_animation_tests.rs`, and through Blender (ignored)
   near and far, from frames 0 and 10, at the default and the Fixture's settings, over two trips; omni-forge's 57
   clips and `watch.fbx` convert byte-identically to before.
11. **The face rig.** Built (`src/facs.rs`, the FACS data; `src/face_rig.rs`, the rig out; `src/takes/face_rig.rs`,
   the rig back): a dynamic head's FACS data decoded and written back byte for byte, its face bones on the head's
   armature, a take of a pose a frame and the face map on the head's mesh node; an edited pose read into a new 5.00
   mesh file's FACS data, decided per component, and what a file can't hold warned of (see The face, As built (slice
   11)). Not built: shape keys (`BlendShapeChannel`s) showing a face. Tested in `src/face_rig_tests.rs`, Roblox's own
   heads and through Blender (ignored); omni-forge's 57 clips and `watch.fbx` convert byte-identically to before.

Unions are built off the list: shown, and made `MeshPart`s with the export option (see Unions, As built); their
operands aren't.

The audit's quick fixes are built in slice 2's code, not a slice of their own: the legacy joints (`Glue`, `ManualGlue`,
`Rotate`, `RotateP`, `RotateV` and `VelocityMotor` as welds, a plain `Motor` as a bone), `VehicleSeat`'s block and a
`Camera`'s place (see Joints, Parts and Places). Tested in `src/parts_tests.rs`, and through Blender (ignored).

## Open questions

Settled by the owner: unions are shown and can be made `MeshPart`s, their operands not (see Unions); one material per part (see Materials); clothing is a
texture on the body, not a card (see Clothing); an `Animation` keeps its id and isn't fetched; `to-fbx` takes the half
turn (see Changes to the rules today). Cards for `MaterialVariant`s, `TerrainDetail`s and effects stay as Cards says;
the owner's decision on cards was about clothing.

To check when built:

- **Mesh versions.** Settled in slice 3 (see Mesh files): Roblox serves 7.00 most, Draco-compressed, read with
  `draco-core`. Still open: whether a 7.00 file's UV runs down as 2.00's does (taken so; a Studio check, a textured
  mesh's texture lined up in Blender). A skinned subset holds 26 bones (settled in slice 6, see Skinned meshes, As
  built).
- **Physics data.** That Roblox works a `MeshPart`'s physics data out again on load when it is left out (a Studio
  check).
- **Skinned bones.** How Roblox finds the bone a skinned mesh's bone name means (a `Bone`, or a part, as an R15 body's
  are taken to be), and how a mesh's bone records sit against its part's `Size` over `InitialSize` (Studio checks). The
  frame a part-named bone bends a part's vertices by is its part's `CFrame`, not its record (settled in Studio: a
  joint's pivot moved leaves the skinned mesh as it was). Slice 6 found a body part mesh's records at a whole body's
  heights, not in its vertices' space (see Skinned meshes, As built), and takes them as the vertices are until Studio
  says otherwise.
- **The corner wedge.** Which corner the `CornerWedge` Roblox draws rises to (a Studio check); slice 2 takes +X, +Y,
  -Z (see Parts).
- **Emission and normal maps.** Whether Blender's exporter writes Emission Strength on `EmissiveFactor` and reads it
  back, and whether Roblox's normal maps are OpenGL's, as Blender's are.
- **Transforms through Blender.** How far a part's place moves through an import and an export, against the float32
  noise Conflicts allows. Measured in slice 2 on the R15 and the parts model only: up to about five float32 steps for a
  part under bones, within the sixteen Conflicts allows there.
- **Layered clothing.** Built as meshes in Blender (slice 8), visible, as a hidden one doesn't keep its place through
  Blender's export (As built (slice 8)). `ReferenceMeshContent` is the inner cage (read). Settled in Studio (run): a
  cage scales with its part's `Size` against `InitialSize`, as slice 8 does; the cage's origin is taken in the scaled
  space too (`CageOrigin`, likely, judged from screenshots); `CageOriginWorld` reports the origin unscaled, so it isn't
  to be read for it. Still to check: whether a `Part`'s cages scale with its `Size` at all, and what a
  `WrapDeformer`'s cage is for.
- **Re-solving a written union** (the operand design, not built). Whether Studio's Separate and then Union of a union whose `ChildData2` rbx-fbx wrote
  puts its operands where they were moved and solves them right (a Studio check, which the owner may run by hand).
- **A union as a `MeshPart` in Studio.** Whether a `MeshPart` made of a union's shape draws as the union did once its
  mesh is uploaded (a Studio check). Collision is settled (run, in Studio): it differs. A union-made `MeshPart`
  collides as its shape, where the stored union collided as its bounding box.
- **A scaled operand container** (the operand design, not built). Whether an operand turned under a container scaled unevenly shows in Blender where
  Roblox puts it.
- **The clothing template on body meshes.** Whether a template lines up on Roblox's R15 and R6 body meshes in Blender
  as Roblox draws it (read, not run), and how a `Shirt` and `Pants` on the torso are layered where both cover it.
- **Face animation against several takes.** Measured (run): with `bake_anim_use_all_actions` on, Blender's default, which
  Animations relies on for several takes in a file, **no shape key animation is exported**; it is written only with the
  option off, as one take of the scene, and animated shape key values come back baked at every frame and shifted one
  frame. Slice 9 picked control bones (see The face, As built (slice 9)); shape keys showing a face, once the FACS
  chunk is decoded, would be display only, driven by nothing Blender writes.
- **Curve animations** (slice 10; Studio checks 7 settled the layout, the key bytes and playback, see As built (slice
  10)). Still open: an `EulerRotationCurve`'s default order for a new curve (`TestCurves`' is 0, `XYZ`), a root folder
  matching part of a rig (the documentation allows it; the editor's clips start at the root part), and how a face
  curve plays.
- **Studio checks the forms need.** A light's place in a part or an attachment, `SpecialMesh`'s `Scale` for its
  primitive types and the shapes of `Prism`, `Pyramid`, `ParallelRamp` and `RightAngleRamp` (`CylinderMesh`'s axis,
  `Cylinder`'s and `Head`'s, and that every round shape is round, are settled), which direction a `Beam`'s `CurveSize1`
  bends and how long a `Trail` is, whether `CharacterMesh`'s overlay is drawn over its base, and whether `MeshPart.JointOffset` moves a skinned mesh against its bones.
