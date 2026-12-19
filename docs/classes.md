# Roblox classes: which have an FBX form

Every class a file can hold, and whether [`mapping.md`](mapping.md) gives it a native form or leaves it to the generic
layer. The generic layer is total: any class is a node carrying all its properties, so nothing here is lost; this is
about what Blender can show and edit.

**Database.** `rbx_reflection_database` 3.0.0, Roblox version 728 (the one in `Cargo.lock`). It has 892 classes:

- 322 services,
- 222 that are no service and carry the `NotCreatable` tag,
- 348 that are neither: the creatable classes, which the table below lists, each once.

(536 classes carry `NotCreatable`, 314 of them services: 322 + 222 + 348 = 892.) A class a file can hold that isn't in
the 348 is under Not creatable, below.

**How it was made.** A program outside the repository read the database's classes, tags and superclass chains, and each
class was then decided by hand from its serialised properties, the code (`src/native.rs`, `src/shapes.rs`,
`src/generic.rs`) and a class audit that ran probes in Blender 5.3.1; mapping.md, Planned forms, has what was run, read
and inferred. The test `the_class_table_lists_each_creatable_class_once` (`src/classes_tests.rs`) checks this file
against the bundled database: every creatable class that is no service is in the table, once, and none else, so the
claim that every class is accounted for stays checkable. A new database version that adds a class fails it until the
class is decided here.

**Native form.**

- **native, built**: code gives it a form today (slices 1 to 11 and the audit's fixes, see mapping.md, Slices).
- **native, planned (slice N, or what it waits on)**: mapping.md designs a form (Cards, Clothing, Animations, Skinned meshes, Planned forms)
  and slice N builds it. Until then the class is a generic empty, apart from a part, whose mesh and place are native.
- **generic only**: no FBX form, or none worth editing in Blender. The class is a node with all its properties as
  custom properties, an empty at its parent's place, as `Humanoid` is. A class that is an empty either way and that
  mapping.md's Summary doesn't name (`Configuration`, `Backpack`) is counted here.

| Native form | Classes |
|---|---|
| built | 77 |
| planned | 0 |
| generic only | 271 |

## Every creatable class

### Parts

14 classes: 14 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `FlagStand`, `Seat`, `SkateboardPlatform`, `SpawnLocation` | native, built | a `Part` subclass: the code takes it by `is_a(Part)`, so a generated mesh of its `Shape` |
| `TrussPart` | native, built | a generated box (the truss lattice is not drawn) |
| `VehicleSeat` | native, built | a generated box of its `Size`: a `BasePart` with no `Shape` (not a `Part`) |
| `CornerWedgePart` | native, built | a generated corner wedge mesh |
| `Part` | native, built | a generated mesh of its `Shape` (`Block`, `Ball`, `Cylinder`, `Wedge`, `CornerWedge`); a `Ball` and a `Cylinder` are round, as Roblox draws them |
| `WedgePart` | native, built | a generated wedge mesh |
| `MeshPart` | native, built | the mesh from its mesh file, a placeholder box without one |
| `IntersectOperation`, `NegateOperation`, `PartOperation`, `UnionOperation` | native, built | a mesh of its solved shape from `SolidMeshHolder`, with every property, coming back from its stored bytes edited or not; a `MeshPart` of its shape with the export option (a `NegateOperation` stays); an empty where the shape can't be read (see `docs/mapping.md`, Unions) |

### Meshes (DataModelMesh)

5 classes: 5 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `CharacterMesh` | native, built | a card: its mesh file, on the R6 part its `BodyPart` names (it has no `Scale` or `Offset`), that part hidden; `BaseTextureContent` and `OverlayTextureContent` on Base Color and Emission; with no such part, a card where it is |
| `FileMesh` | native, built | a card on its part: its mesh file, scaled by `Scale` (in the file's own units) and moved by `Offset`; a placeholder box where the file isn't given |
| `SpecialMesh` | native, built | a card: its mesh file for `MeshType` `FileMesh`, a generated mesh of the part's `Size` times `Scale` at `Offset` (the part hidden) for every other `MeshType` |
| `BlockMesh`, `CylinderMesh` | native, built | reshapes its part as Roblox draws it: a box or a round cylinder along Y of `Size` times `Scale` at `Offset`, the part's own shape hidden |

### Joints

14 classes: 14 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `AnimationConstraint` | native, built | a bone between its two attachments, as a `Motor6D`'s; the bone's rest comes back in the attachments' `CFrame`s, `Transform` and the physics generic |
| `Motor` | native, built | a bone, as `Motor6D` (its base class); `DesiredAngle` and `MaxVelocity` generic |
| `Motor6D` | native, built | a bone, its part's mesh hung from it |
| `Rotate`, `RotateP`, `RotateV`, `VelocityMotor` | native, built | a legacy hinge that holds its parts at `C0` and `C1` at rest: a weld; its angles and runtime rotation generic |
| `Glue`, `ManualGlue` | native, built | a weld, as `Weld` (a `JointInstance` that is no `Motor`); `F0` to `F3` generic |
| `ManualWeld`, `RigidConstraint`, `Snap`, `Weld`, `WeldConstraint` | native, built | a weld: the moved part's mesh parented to the other's, plus a weld empty |

### Physics constraints and movers

40 classes: 0 built, 0 planned, 40 generic only.

| Class | Native form | Why |
|---|---|---|
| `NoCollisionConstraint` | generic only | a collision filter between two parts: no FBX form |
| `BodyAngularVelocity`, `BodyForce`, `BodyGyro`, `BodyPosition`, `BodyThrust`, `BodyVelocity`, `RocketPropulsion` | generic only | a legacy body mover: forces, no FBX form |
| `AlignOrientation`, `AlignPosition`, `AngularVelocity`, `BallSocketConstraint`, `CylindricalConstraint`, `HingeConstraint`, `LineForce`, `LinearVelocity`, `Plane`, `PlaneConstraint`, `PrismaticConstraint`, `RodConstraint`, `RopeConstraint`, `SpringConstraint`, `Torque`, `TorsionSpringConstraint`, `UniversalConstraint`, `VectorForce` | generic only | a physics constraint: no FBX or Blender-FBX form (Blender rigid body constraints are not in FBX); its geometry is its attachments, which are native empties |
| `AirController`, `ClimbController`, `ControllerManager`, `GroundController`, `HumanoidController`, `SkateboardController`, `SwimController`, `VehicleController` | generic only | character controller, behaviour only |
| `Hole`, `MotorFeature` | generic only | legacy surface feature, no FBX form |
| `AtmosphereSensor`, `BuoyancySensor`, `ControllerPartSensor`, `FluidForceSensor` | generic only | physics sensor, no FBX form |

### Attachments and bones

3 classes: 2 built, 0 planned, 1 generic only.

| Class | Native form | Why |
|---|---|---|
| `Attachment` | native, built | an empty under its part's mesh at its `CFrame` |
| `Bone` | native, built | a bone of its assembly's armature, which a skinned mesh's clusters can be on |
| `StudioAttachment` | generic only | Studio's own placement helper, not content |

### Hierarchy (models, folders, tools, accessories)

15 classes: 12 built, 0 planned, 3 generic only.

| Class | Native form | Why |
|---|---|---|
| `Actor`, `Flag`, `HopperBin`, `ProceduralModel`, `Tool`, `WorldModel` | native, built | a `Model` subclass: an empty at its `WorldPivotData` (`is_a(Model)`) |
| `Model` | native, built | an empty at its `WorldPivotData` |
| `Accessory`, `Folder` | native, built | an empty with no place |
| `Accoutrement`, `Hat` | native, built | as `Accessory`: an empty with no place; its `Handle` hangs from its body part by the `Weld` Roblox names `AccessoryWeld` |
| `GeneratedFolder` | native, built | as `Folder` (`is_a(Folder)`) |
| `Backpack`, `Configuration`, `StarterGear` | generic only | a container with no place: an empty is all it needs |

### Animation

22 classes: 11 built, 0 planned, 11 generic only.

| Class | Native form | Why |
|---|---|---|
| `KeyframeSequence` | native, built | an animation take, plus an empty holding the stored sequence |
| `Keyframe`, `KeyframeMarker`, `Pose` | native, built | inside its `KeyframeSequence`'s take and stored sequence, not a node |
| `NumberPose` | native, built | a face (FACS) control's value in a `KeyframeSequence`: in a `FaceControls` Folder under a pose, its control bone's move along X in the sequence's take (slice 9); anywhere else, its sequence is generic |
| `EulerRotationCurve`, `FloatCurve`, `RotationCurve`, `Vector3Curve` | native, built | a curve of a `CurveAnimation` laid out as its rig's joints: inside its take and stored clip, not a node, an edited one fitted again curve by curve (slice 10, mapping.md, Curve animations); anywhere else, its clip is generic |
| `MarkerCurve` | native, built | inside its `CurveAnimation`'s stored clip, kept byte for byte, as a `KeyframeMarker` is: its `ValuesAndTimes` isn't decoded and no take shows it |
| `CurveAnimation` | native, built | the Animation Editor's curve clip: a take as a `KeyframeSequence`'s, plus an empty holding the stored clip, kept for an unedited round trip (slice 10); one not laid out as its rig's joints, or with curves that can't be read, is a generic empty |
| `Animation` | generic only | an asset id (owner's decision: an Animation keeps its id) |
| `CompositeValueCurve`, `ValueCurve` | generic only | curve of a non-transform value: Blender's FBX carries no animated custom property |
| `AnimationRigData` | generic only | opaque binary rig data; under a `KeyframeSequence` or a `CurveAnimation` (every clip the Animation Editor saves has one) it is kept in the clip's stored copy, and the clip is still a take |
| `IKControl` | generic only | runtime IK solver; Blender IK constraints are not in FBX |
| `AnimationController`, `AnimationGraphDefinition`, `AnimationNodeDefinition`, `Animator`, `RTAnimationTracker`, `TrackerStreamAnimation` | generic only | runtime player or graph, no FBX form |

### Surfaces and materials

5 classes: 5 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `Texture` | native, built | a card as `Decal`, its UVs tiled by `StudsPerTileU` and `StudsPerTileV` and offset by `OffsetStudsU` and `OffsetStudsV` |
| `MaterialVariant`, `TerrainDetail` | native, built | a card: a quad of `StudsPerTile` with its five maps |
| `Decal` | native, built | a card: a quad on its part's `Face` with its images; `Color3`, `Transparency`, `UVOffset`, `UVScale` and `Rotation` as Cards says |
| `SurfaceAppearance` | native, built | its `MeshPart`'s FBX material, an image per map; under anything else, a generic empty |

### Character and avatar

18 classes: 7 built, 0 planned, 11 generic only.

| Class | Native form | Why |
|---|---|---|
| `Pants`, `Shirt`, `ShirtGraphic` | native, built | one FBX material in a slot of each body part it covers; with no body, a generic empty |
| `WrapTarget` | native, built | on a part, a body's outer cage (`CageMeshContent`) as a mesh, `<part>_OuterCage`, at `CageOrigin`; elsewhere, a generic empty |
| `WrapDeformer` | native, built | on a part, its cage (`CageMeshContent`) as a mesh, `<part>_Cage`, at `CageOrigin`; elsewhere, a generic empty |
| `WrapLayer` | native, built | on a part, layered clothing's inner and outer cages as meshes, `<part>_InnerCage` and `<part>_OuterCage`, at `ReferenceOrigin` and `CageOrigin`; elsewhere, a generic empty |
| `FaceControls` | native, built (slice 11) | marks a dynamic head; the face rig (the face bones on the head's armature, a take of a pose a frame, `Frame<N>` and `RootFaceJoint` on the head's mesh node) is made from the head mesh's FACS data, and an edited pose comes back in a new 5.00 mesh file's FACS data; the instance itself, and its `InternalOverrideFACSData`, stay a generic empty |
| `BodyColors` | generic only | Roblox sets the body parts' Color from it on load, and Studio has already done so in a saved file; the looks show the parts' Color |
| `WrapTextureTransfer` | generic only | a texture-transfer setting for cages (`ReferenceCageMeshContent`, UV bounds): generic until its use is known |
| `AccessoryDescription`, `BodyPartDescription`, `HumanoidDescription`, `MakeupDescription` | generic only | avatar description data, applied by Roblox at runtime |
| `Humanoid` | generic only | behaviour and scaling settings; HipHeight and the rest stay custom properties |
| `HiddenSurfaceRemovalAsset` | generic only | layered clothing hidden-surface data, binary, derived by Roblox |
| `Skin` | generic only | legacy skin BrickColor, no FBX form |
| `DigitsRigDescription`, `HumanoidRigDescription` | generic only | retargeting map of Refs to joints; carried as Refs |

### Lights

3 classes: 3 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `PointLight` | native, built | an FBX `Light`, type 0 (point), at its parent's place; colour, brightness and shadows come back as edited in Blender (run) |
| `SpotLight` | native, built | an FBX `Light`, type 2 (spot), aimed out of its `Face`; `Angle` as the cone (run) |
| `SurfaceLight` | native, built | an FBX `Light`; Blender imports an area light as a point, so it is written as a spot at the centre of its face (run) |

### Cameras

1 classes: 1 built, 0 planned, 0 generic only.

| Class | Native form | Why |
|---|---|---|
| `Camera` | native, built | an FBX `Camera` at its `CFrame`, `FieldOfView` as `FocalLength` over a 24 mm `FilmHeight`; lens and place come back as edited in Blender (run) |

### Effects and environment

18 classes: 3 built, 0 planned, 15 generic only.

| Class | Native form | Why |
|---|---|---|
| `Beam`, `Trail` | native, built | a card with its `TextureContent`: a `Beam` a ribbon from `Attachment0` to `Attachment1` (a quad where either isn't in the tree), a `Trail` a quad between its two |
| `ParticleEmitter` | native, built | a card: a quad with its `TextureContent` |
| `Atmosphere`, `Clouds`, `Sky` | generic only | a place's environment (Lighting), not a model's; FBX has no environment |
| `BloomEffect`, `BlurEffect`, `ColorCorrectionEffect`, `ColorGradingEffect`, `DepthOfFieldEffect`, `SunRaysEffect` | generic only | a post-processing effect, no FBX form |
| `Fire`, `Smoke`, `Sparkles` | generic only | legacy procedural effect with no image or shape: no FBX form |
| `Highlight` | generic only | render outline of an adornee, no FBX form |
| `Explosion`, `ForceField` | generic only | runtime effect (a blast, a shield), no FBX form |

### 3D adornments and handles

17 classes: 0 built, 0 planned, 17 generic only.

| Class | Native form | Why |
|---|---|---|
| `ArcHandles`, `BoxHandleAdornment`, `ConeHandleAdornment`, `CylinderHandleAdornment`, `FloorWire`, `Handles`, `ImageHandleAdornment`, `LineHandleAdornment`, `ParabolaAdornment`, `PyramidHandleAdornment`, `SelectionBox`, `SelectionPartLasso`, `SelectionPointLasso`, `SelectionSphere`, `SphereHandleAdornment`, `SurfaceSelection`, `WireframeHandleAdornment` | generic only | an editor or runtime gizmo drawn over an adornee, not content |

### GUI

39 classes: 0 built, 0 planned, 39 generic only.

| Class | Native form | Why |
|---|---|---|
| `Path2D` | generic only | 2D interface path, no FBX form |
| `AdGui`, `BillboardGui`, `CanvasGroup`, `Frame`, `GuiMain`, `ImageButton`, `ImageLabel`, `RelativeGui`, `ScreenGui`, `ScrollingFrame`, `SurfaceGui`, `TextBox`, `TextButton`, `TextChannelWindow`, `TextLabel`, `UIAspectRatioConstraint`, `UICorner`, `UIDragDetector`, `UIFlexItem`, `UIGradient`, `UIGridLayout`, `UIListLayout`, `UIPadding`, `UIPageLayout`, `UIScale`, `UIShadow`, `UISizeConstraint`, `UIStroke`, `UITableLayout`, `UITextSizeConstraint`, `VideoDisplay`, `VideoFrame`, `ViewportFrame` | generic only | 2D interface: no place in an FBX scene (a SurfaceGui or BillboardGui's contents can't be drawn as a texture by the library) |
| `StyleDerive`, `StyleLink`, `StyleQuery`, `StyleRule`, `StyleSheet` | generic only | a StyleSheet piece for UI, no FBX form |

### Sound and audio

40 classes: 0 built, 0 planned, 40 generic only.

| Class | Native form | Why |
|---|---|---|
| `AudioAnalyzer`, `AudioChannelMixer`, `AudioChannelSplitter`, `AudioChorus`, `AudioCompressor`, `AudioDeviceInput`, `AudioDeviceOutput`, `AudioDistortion`, `AudioEcho`, `AudioEmitter`, `AudioEqualizer`, `AudioFader`, `AudioFilter`, `AudioFlanger`, `AudioGate`, `AudioLimiter`, `AudioListener`, `AudioPitchShifter`, `AudioPlayer`, `AudioRecorder`, `AudioReverb`, `AudioSearchParams`, `AudioSpeechToText`, `AudioTextToSpeech`, `AudioTremolo`, `ChorusSoundEffect`, `CompressorSoundEffect`, `DistortionSoundEffect`, `EchoSoundEffect`, `EqualizerSoundEffect`, `FlangeSoundEffect`, `PitchShiftSoundEffect`, `ReverbSoundEffect`, `Sound`, `SoundGroup`, `TremoloSoundEffect`, `Wire` | generic only | audio: FBX and Blender's FBX carry no sound |
| `HapticEffect` | generic only | haptics: no FBX form |
| `VideoDeviceInput`, `VideoPlayer` | generic only | video: no FBX form |

### Scripts and code

11 classes: 0 built, 0 planned, 11 generic only.

| Class | Native form | Why |
|---|---|---|
| `AuroraScript`, `LocalScript`, `ModuleScript`, `Script` | generic only | code: Source is a String custom property |
| `BindableEvent`, `BindableFunction`, `CustomEvent`, `CustomEventReceiver`, `RemoteEvent`, `RemoteFunction`, `UnreliableRemoteEvent` | generic only | messaging between scripts, no FBX form |

### Values

13 classes: 0 built, 0 planned, 13 generic only.

| Class | Native form | Why |
|---|---|---|
| `BinaryStringValue`, `BoolValue`, `BrickColorValue`, `CFrameValue`, `Color3Value`, `DoubleConstrainedValue`, `IntConstrainedValue`, `IntValue`, `NumberValue`, `ObjectValue`, `RayValue`, `StringValue`, `Vector3Value` | generic only | a value for scripts; a CFrameValue or Vector3Value is data, not a place in the scene |

### Interaction and gameplay

39 classes: 0 built, 0 planned, 39 generic only.

| Class | Native form | Why |
|---|---|---|
| `ExperienceInviteOptions`, `Hint`, `Message`, `Player`, `Team`, `TeleportOptions`, `Tween` | generic only | a game object of the session, not content |
| `AdPortal` | generic only | an in-world ad surface, served by Roblox |
| `AvatarAbilityRules`, `AvatarAccessoryRules`, `AvatarAnimationRules`, `AvatarBodyRules`, `AvatarClothingRules`, `AvatarCollisionRules`, `AvatarRules` | generic only | avatar rules for the experience, settings only |
| `DataStoreGetOptions`, `DataStoreIncrementOptions`, `DataStoreOptions`, `DataStoreSetOptions` | generic only | data store request options, script objects |
| `ClickDetector`, `Dialog`, `DialogChoice`, `DragDetector`, `InputAction`, `InputBinding`, `InputContext`, `ProximityPrompt` | generic only | input or interaction behaviour, no FBX form |
| `PathfindingLink`, `PathfindingModifier` | generic only | navigation data, no FBX form |
| `Noise`, `OperationGraph`, `RealtimeMedia` | generic only | realtime media or procedural data object, no FBX form |
| `BubbleChatMessageProperties`, `GetTextBoundsParams`, `LocalizationTable`, `TextChannel`, `TextChatCommand`, `TextChatMessageProperties`, `TextGenerator` | generic only | text chat object, no FBX form |

### Terrain and geometry data

2 classes: 0 built, 0 planned, 2 generic only.

| Class | Native form | Why |
|---|---|---|
| `PartOperationAsset` | generic only | a published union's stored data; a published union's `SolidModel` isn't read |
| `TerrainRegion` | generic only | voxels (a TerrainRegion copy): a mesh could be made one way, never read back into voxels |

### Studio, plugins, debugging, tests

29 classes: 0 built, 0 planned, 29 generic only.

| Class | Native form | Why |
|---|---|---|
| `AdvancedDragger`, `Annotation`, `Breakpoint`, `CustomLog`, `DebuggerWatch`, `Dragger`, `ExplorerFilter`, `FunctionalTest`, `InternalSyncItem`, `PluginAction`, `PluginCapabilities`, `ReflectionMetadata`, `ReflectionMetadataCallbacks`, `ReflectionMetadataClass`, `ReflectionMetadataClasses`, `ReflectionMetadataEnum`, `ReflectionMetadataEnumItem`, `ReflectionMetadataEnums`, `ReflectionMetadataEvents`, `ReflectionMetadataFunctions`, `ReflectionMetadataMember`, `ReflectionMetadataProperties`, `ReflectionMetadataYieldFunctions`, `RenderingTest`, `StandalonePluginScripts`, `StudioCallout`, `VisualizationMode`, `VisualizationModeCategory`, `WorkspaceAnnotation` | generic only | Studio, plugin, debugger or engine metadata, not content |

## Not creatable, but found in files

The converter meets these too (read, the database and the code):

- `Terrain`: a `BasePart` that `shapes::of` gives no mesh, so an empty; generic only, as its voxels can be meshed one way
  and never read back.
- `Platform`: a `Part` subclass, a generated mesh by `is_a(Part)` (built).
- `Status`: a deprecated `Model`, an empty at its pivot (built).
- `PackageLink`, `TouchTransmitter`: generic only.

## Abstract classes that decide a family

`BasePart` (a place, `CFrame`), `FormFactorPart` and `Part` (the generated shapes), `TriangleMeshPart` (physics data),
`PartOperation` (unions, their solved shape), `JointInstance` (`Part0`, `Part1`, `C0`, `C1`, `Enabled`: every class under it is
a joint, a bone if it is a `Motor` and a weld otherwise), `Constraint` (attachment-based), `Light` (`Brightness`,
`Color`, `Enabled`, `Shadows`), `DataModelMesh` (`Scale`, `Offset`, `VertexColor`), `BaseWrap` (cages),
`CharacterAppearance`, `PVInstance` (`Model` and `Camera`), `GuiBase2d`, `ValueBase` and `LuaSourceContainer`.
