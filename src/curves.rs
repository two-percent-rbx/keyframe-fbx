//! A `CurveAnimation`, the Animation Editor's curve clip, read from a model
//! and played as its curves give it (`docs/mapping.md`, Curve animations,
//! As built (slice 10)).
//!
//! What a curve holds (read: curves saved by Studio, `TestCurves`, and
//! clips saved by the Animation Editor): a `FloatCurve`'s and a
//! `RotationCurve`'s keys are in its `ValuesAndTimes`, a little-endian
//! `BinaryString`; a `Vector3Curve` and an `EulerRotationCurve` hold none of
//! their own, only `FloatCurve`s named `X`, `Y` and `Z`, an axis the editor
//! doesn't key being an empty curve. A `MarkerCurve`'s isn't decoded, and
//! stays as it is. A key's tangent is set or not by its flags; the bytes of
//! one that isn't set are kept but not played, as Studio stores there a
//! mirror of the other tangent, the next segment's slope or 0.
//!
//! How a clip is laid out (confirmed on clips the Animation Editor saved):
//! a `Folder` for each joint, named after the part it moves and nested as
//! the joints are, each holding a `Vector3Curve` `Position` and an
//! `EulerRotationCurve` or `RotationCurve` `Rotation`, which are the joint's
//! `Transform` as a `KeyframeSequence`'s `Pose` is; a `FaceControls` Folder
//! of `FloatCurve`s named after FACS controls under a joint's folder (the
//! head's) for a face; `MarkerCurve`s at the top, and anywhere; and the
//! editor's `AnimationRigData` at the top, kept as it is.
//!
//! How a curve plays (confirmed in Studio's playback): a key's
//! interpolation shapes the segment after it, Constant holding its value,
//! Linear lerping (a rotation slerping) and Cubic a Hermite spline of the
//! key's right tangent and the next key's left tangent, in units a second, a
//! tangent that isn't set being 0; a rotation's Cubic segment is the slerp
//! eased by that spline from 0 to 1, its tangents per second times the
//! segment's length on that easing, and a slerp goes the shorter way round.
//! Before its first key a curve holds that key's value and after its last
//! its last key's. An Euler curve's angles are radians, composed in its
//! `RotationOrder`: `XYZ` as Rx·Ry·Rz, `CFrame.Angles`, and the other orders
//! permuting it.

use super::{
    MAX_POSES, Priority,
    math::{self, Mat3, Quat, Vec3},
    model,
    sequence::{self, Face, FaceKey, Pose, Sequence},
};
use anyhow::{Context, bail, ensure};
use rbx_dom_weak::{
    Instance, WeakDom,
    types::{BinaryString, Ref, Variant},
};

/// A curve's time unit: its keys' times are whole ticks of 1/2400 seconds.
pub const TICKS_PER_SECOND: u32 = 2400;
/// The frame rates of `sequence::FRAME_RATES` whose frames are whole ticks,
/// lowest first: a curve clip's take is at one of them.
pub const FRAME_RATES: [u32; 4] = [60, 120, 300, 600];

/// The `ValuesAndTimes` version Studio writes for each curve.
const FLOAT_VERSION: u32 = 2;
const ROTATION_VERSION: u32 = 1;
/// The version of the times that follow the keys.
const TIMES_VERSION: u32 = 1;
/// A `FloatCurve` key's tangent flags: which of its tangents are set.
pub const LEFT_SET: u8 = 1;
pub const RIGHT_SET: u8 = 2;
/// A `RotationCurve` key's byte: its interpolation in the low two bits, and
/// above them its tangent flags, this one for its left tangent set and the
/// next for its right (confirmed: Studio's `GetKeys` and playback agree).
pub const ROTATION_LEFT_SET: u8 = 0x04;
pub const ROTATION_RIGHT_SET: u8 = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interpolation {
    Constant,
    Linear,
    Cubic,
}

impl Interpolation {
    fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            0 => Some(Self::Constant),
            1 => Some(Self::Linear),
            2 => Some(Self::Cubic),
            _ => None,
        }
    }

    fn bits(self) -> u8 {
        match self {
            Self::Constant => 0,
            Self::Linear => 1,
            Self::Cubic => 2,
        }
    }
}

/// A `FloatCurve` key as `ValuesAndTimes` holds it: a tangent that isn't
/// set is stored too, and kept, but plays as 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatKey {
    /// In ticks.
    pub time: u32,
    pub interpolation: Interpolation,
    pub flags: u8,
    pub value: f32,
    pub left: f32,
    pub right: f32,
}

impl FloatKey {
    /// The tangent leaving the key, a second, 0 where it isn't set.
    fn right_tangent(&self) -> f64 {
        if self.flags & RIGHT_SET != 0 {
            f64::from(self.right)
        } else {
            0.0
        }
    }

    fn left_tangent(&self) -> f64 {
        if self.flags & LEFT_SET != 0 {
            f64::from(self.left)
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FloatCurve {
    pub keys: Vec<FloatKey>,
}

/// A `RotationCurve` key as `ValuesAndTimes` holds it, its first byte as it
/// is: the interpolation in its low two bits and the tangent flags above
/// them (`ROTATION_LEFT_SET`, `ROTATION_RIGHT_SET`). A tangent that isn't
/// set is stored too, and kept, but plays as 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotationKey {
    pub time: u32,
    pub byte: u8,
    /// The quaternion's x, y, z and w.
    pub rotation: [f32; 4],
    pub left: f32,
    pub right: f32,
}

impl RotationKey {
    pub fn interpolation(&self) -> Interpolation {
        Interpolation::from_bits(self.byte & 0b11).expect("a read key's interpolation is known")
    }

    /// The tangent leaving the key, a second, 0 where it isn't set.
    fn right_tangent(&self) -> f64 {
        if self.byte & ROTATION_RIGHT_SET != 0 {
            f64::from(self.right)
        } else {
            0.0
        }
    }

    fn left_tangent(&self) -> f64 {
        if self.byte & ROTATION_LEFT_SET != 0 {
            f64::from(self.left)
        } else {
            0.0
        }
    }

    /// The key's turn as a quaternion, w first.
    pub fn quat(&self) -> Quat {
        let [x, y, z, w] = self.rotation.map(f64::from);
        let length = (w * w + x * x + y * y + z * z).sqrt();
        if length == 0.0 {
            return math::NO_TURN;
        }
        [w / length, x / length, y / length, z / length]
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RotationCurve {
    pub keys: Vec<RotationKey>,
}

/// Reads little-endian `u32`s and the rest off a byte string.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> anyhow::Result<&'a [u8]> {
        let end = self.at.checked_add(count).context("too long")?;
        let found = self
            .data
            .get(self.at..end)
            .with_context(|| format!("it ends at byte {}, inside a field", self.data.len()))?;
        self.at = end;
        Ok(found)
    }

    fn u8(&mut self) -> anyhow::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> anyhow::Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    /// The times after the keys, `count` of them, and nothing after them.
    fn times(&mut self, count: usize) -> anyhow::Result<Vec<u32>> {
        let version = self.u32()?;
        ensure!(
            version == TIMES_VERSION,
            "its times are of version {version}, and only {TIMES_VERSION} is known"
        );
        let times = self.u32()? as usize;
        ensure!(
            times == count,
            "it has {count} keys and {times} times, which should be one a key"
        );
        let times: Vec<u32> = (0..count)
            .map(|_| self.u32())
            .collect::<anyhow::Result<_>>()?;
        ensure!(
            self.at == self.data.len(),
            "it has {} bytes past its times",
            self.data.len() - self.at
        );
        ensure!(
            times.windows(2).all(|pair| pair[0] <= pair[1]),
            "its times aren't in order"
        );
        Ok(times)
    }
}

/// The keys of a `FloatCurve`'s `ValuesAndTimes`. The error says what isn't
/// as Studio writes it: a version other than 2, an interpolation or a
/// tangent flag not known, or a length the keys don't fill.
pub fn read_float(data: &[u8]) -> anyhow::Result<FloatCurve> {
    let mut bytes = Bytes { data, at: 0 };
    let version = bytes.u32()?;
    ensure!(
        version == FLOAT_VERSION,
        "it is of version {version}, and only {FLOAT_VERSION} is known"
    );
    let count = bytes.u32()? as usize;
    ensure!(
        count.saturating_mul(14) <= data.len(),
        "it says it has {count} keys, more than its bytes hold"
    );
    let mut keys = Vec::with_capacity(count);
    for key in 0..count {
        let bits = bytes.u8()?;
        let interpolation = Interpolation::from_bits(bits)
            .with_context(|| format!("its key {key} has interpolation {bits}, not known"))?;
        let flags = bytes.u8()?;
        ensure!(
            flags & !(LEFT_SET | RIGHT_SET) == 0,
            "its key {key} has tangent flags {flags:#04x}, not known"
        );
        keys.push(FloatKey {
            time: 0,
            interpolation,
            flags,
            value: bytes.f32()?,
            left: bytes.f32()?,
            right: bytes.f32()?,
        });
    }
    for (key, time) in keys.iter_mut().zip(bytes.times(count)?) {
        key.time = time;
    }
    Ok(FloatCurve { keys })
}

pub fn write_float(curve: &FloatCurve) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + curve.keys.len() * 18);
    out.extend(FLOAT_VERSION.to_le_bytes());
    out.extend((curve.keys.len() as u32).to_le_bytes());
    for key in &curve.keys {
        out.push(key.interpolation.bits());
        out.push(key.flags);
        out.extend(key.value.to_le_bytes());
        out.extend(key.left.to_le_bytes());
        out.extend(key.right.to_le_bytes());
    }
    write_times(&mut out, curve.keys.iter().map(|key| key.time));
    out
}

fn write_times(out: &mut Vec<u8>, times: impl ExactSizeIterator<Item = u32>) {
    out.extend(TIMES_VERSION.to_le_bytes());
    out.extend((times.len() as u32).to_le_bytes());
    for time in times {
        out.extend(time.to_le_bytes());
    }
}

/// The keys of a `RotationCurve`'s `ValuesAndTimes`. The error says what
/// isn't as Studio writes it: a version other than 1, a key's byte with
/// bits above its tangent flags or an interpolation not known, or a length
/// the keys don't fill.
pub fn read_rotation(data: &[u8]) -> anyhow::Result<RotationCurve> {
    let mut bytes = Bytes { data, at: 0 };
    let version = bytes.u32()?;
    ensure!(
        version == ROTATION_VERSION,
        "it is of version {version}, and only {ROTATION_VERSION} is known"
    );
    let count = bytes.u32()? as usize;
    ensure!(
        count.saturating_mul(25) <= data.len(),
        "it says it has {count} keys, more than its bytes hold"
    );
    let mut keys = Vec::with_capacity(count);
    for key in 0..count {
        let byte = bytes.u8()?;
        ensure!(
            byte & !0x0f == 0 && Interpolation::from_bits(byte & 0b11).is_some(),
            "its key {key} has the byte {byte:#04x}, where only an interpolation of 0 to 2 in \
             bits 0 and 1 and the tangent flags 0x04 and 0x08 are known"
        );
        let rotation = [bytes.f32()?, bytes.f32()?, bytes.f32()?, bytes.f32()?];
        keys.push(RotationKey {
            time: 0,
            byte,
            rotation,
            left: bytes.f32()?,
            right: bytes.f32()?,
        });
    }
    for (key, time) in keys.iter_mut().zip(bytes.times(count)?) {
        key.time = time;
    }
    Ok(RotationCurve { keys })
}

pub fn write_rotation(curve: &RotationCurve) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + curve.keys.len() * 29);
    out.extend(ROTATION_VERSION.to_le_bytes());
    out.extend((curve.keys.len() as u32).to_le_bytes());
    for key in &curve.keys {
        out.push(key.byte);
        for value in key.rotation {
            out.extend(value.to_le_bytes());
        }
        out.extend(key.left.to_le_bytes());
        out.extend(key.right.to_le_bytes());
    }
    write_times(&mut out, curve.keys.iter().map(|key| key.time));
    out
}

/// A cubic Hermite spline from `from` to `to`, `alpha` of the way, with the
/// tangents `out` leaving `from` and `into` reaching `to` over the segment.
fn hermite(from: f64, to: f64, out: f64, into: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let a3 = a2 * alpha;
    (2.0 * a3 - 3.0 * a2 + 1.0) * from
        + (a3 - 2.0 * a2 + alpha) * out
        + (-2.0 * a3 + 3.0 * a2) * to
        + (a3 - a2) * into
}

/// Where `seconds` falls among `times`, in ticks: before the first, after
/// the last, or `alpha` of the way through the segment from key `at`.
enum Place {
    First,
    Last,
    Between { at: usize, alpha: f64, span: f64 },
}

fn place(times: &[u32], seconds: f64) -> Place {
    let ticks = seconds * f64::from(TICKS_PER_SECOND);
    let first = f64::from(times[0]);
    let last = f64::from(*times.last().unwrap());
    if ticks <= first {
        return Place::First;
    }
    if ticks >= last {
        return Place::Last;
    }
    let at = times.partition_point(|&time| f64::from(time) <= ticks) - 1;
    let (start, end) = (f64::from(times[at]), f64::from(times[at + 1]));
    Place::Between {
        at,
        alpha: (ticks - start) / (end - start),
        span: (end - start) / f64::from(TICKS_PER_SECOND),
    }
}

impl FloatCurve {
    /// Its value at `seconds`, `None` where it has no key.
    pub fn sample(&self, seconds: f64) -> Option<f64> {
        let times: Vec<u32> = self.keys.iter().map(|key| key.time).collect();
        let first = self.keys.first()?;
        Some(match place(&times, seconds) {
            Place::First => f64::from(first.value),
            Place::Last => f64::from(self.keys.last().unwrap().value),
            Place::Between { at, alpha, span } => {
                segment(&self.keys[at], &self.keys[at + 1], alpha, span)
            }
        })
    }
}

/// The value `alpha` of the way from `from` to `to`, `span` seconds apart.
fn segment(from: &FloatKey, to: &FloatKey, alpha: f64, span: f64) -> f64 {
    let (a, b) = (f64::from(from.value), f64::from(to.value));
    match from.interpolation {
        Interpolation::Constant => a,
        Interpolation::Linear => a + (b - a) * alpha,
        Interpolation::Cubic => hermite(
            a,
            b,
            from.right_tangent() * span,
            to.left_tangent() * span,
            alpha,
        ),
    }
}

/// The turn `alpha` of the way from `a` to `b`, the shorter way round, as
/// Roblox slerps (confirmed in Studio's playback: identity to 200° about Y
/// is -80° halfway).
pub fn slerp(a: &Quat, b: &Quat, alpha: f64) -> Quat {
    let b = math::same_side(a, b);
    let cosine = math::dot(a, &b).min(1.0);
    if cosine > 0.999_999_9 {
        return math::nlerp(a, &b, alpha);
    }
    let angle = cosine.acos();
    let sine = angle.sin();
    let (wa, wb) = (
        ((1.0 - alpha) * angle).sin() / sine,
        (alpha * angle).sin() / sine,
    );
    [0, 1, 2, 3].map(|i| a[i] * wa + b[i] * wb)
}

impl RotationCurve {
    /// Its turn at `seconds`, `None` where it has no key.
    pub fn sample(&self, seconds: f64) -> Option<Quat> {
        let times: Vec<u32> = self.keys.iter().map(|key| key.time).collect();
        let first = self.keys.first()?;
        Some(match place(&times, seconds) {
            Place::First => first.quat(),
            Place::Last => self.keys.last().unwrap().quat(),
            Place::Between { at, alpha, span } => {
                let (from, to) = (&self.keys[at], &self.keys[at + 1]);
                let eased = match from.interpolation() {
                    Interpolation::Constant => 0.0,
                    Interpolation::Linear => alpha,
                    Interpolation::Cubic => hermite(
                        0.0,
                        1.0,
                        from.right_tangent() * span,
                        to.left_tangent() * span,
                        alpha,
                    ),
                };
                slerp(&from.quat(), &to.quat(), eased)
            }
        })
    }
}

/// The axes of a `RotationOrder`, outermost first: `XYZ` (0) is
/// `Rx * Ry * Rz`, as `CFrame.fromEulerAnglesXYZ` composes it.
pub fn order_axes(order: u32) -> Option<[usize; 3]> {
    Some(match order {
        0 => [0, 1, 2],
        1 => [0, 2, 1],
        2 => [1, 2, 0],
        3 => [1, 0, 2],
        4 => [2, 0, 1],
        5 => [2, 1, 0],
        _ => return None,
    })
}

fn axis_turn(axis: usize, radians: f64) -> Mat3 {
    let (sine, cosine) = radians.sin_cos();
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, cosine, -sine], [0.0, sine, cosine]],
        1 => [[cosine, 0.0, sine], [0.0, 1.0, 0.0], [-sine, 0.0, cosine]],
        _ => [[cosine, -sine, 0.0], [sine, cosine, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// The turn of Euler angles in radians, by axis X, Y and Z, composed in the
/// order of `axes` (`order_axes`).
pub fn euler_turn(axes: [usize; 3], angles: &Vec3) -> Mat3 {
    let [a, b, c] = axes;
    math::mul(
        &axis_turn(a, angles[a]),
        &math::mul(&axis_turn(b, angles[b]), &axis_turn(c, angles[c])),
    )
}

/// `angle` moved by whole turns to within half a turn of `near`.
fn wrapped_near(angle: f64, near: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    angle + ((near - angle) / turn).round() * turn
}

/// The Euler angles in radians, by axis, of a turn composed in the order of
/// `axes`, nearest `reference`: of its two solutions, each angle moved by
/// whole turns towards the reference's, the one nearer it. Near the gimbal
/// lock, where the outer and inner angles are one turn, the outer is the
/// reference's and the inner the rest of it, so an angle no edit moved stays
/// where it was.
pub fn euler_angles(rotation: &Mat3, axes: [usize; 3], reference: &Vec3) -> Vec3 {
    // The permutation taking X, Y, Z to the order's axes, under which the
    // turn is an XYZ one, each angle negated where it reflects.
    let mut permutation = [[0.0; 3]; 3];
    for (slot, &axis) in axes.iter().enumerate() {
        permutation[axis][slot] = 1.0;
    }
    let sign = math::determinant(&permutation);
    let xyz = math::mul(
        &math::transpose(&permutation),
        &math::mul(rotation, &permutation),
    );
    let reference_xyz = [0, 1, 2].map(|slot| sign * reference[axes[slot]]);
    let sine = xyz[0][2].clamp(-1.0, 1.0);
    let cosine = xyz[0][0].hypot(xyz[0][1]);
    let solutions: Vec<Vec3> = if cosine < 1e-7 {
        // Rx(a) Ry(±1/4 turn) Rz(c): only a + c (a - c below) is known.
        let middle = if sine > 0.0 {
            std::f64::consts::FRAC_PI_2
        } else {
            -std::f64::consts::FRAC_PI_2
        };
        let joined = xyz[1][0].atan2(xyz[1][1]);
        let outer = reference_xyz[0];
        let inner = if sine > 0.0 {
            joined - outer
        } else {
            joined + outer
        };
        vec![[outer, middle, inner]]
    } else {
        let outer = (-xyz[1][2]).atan2(xyz[2][2]);
        let middle = sine.atan2(cosine);
        let inner = (-xyz[0][1]).atan2(xyz[0][0]);
        let pi = std::f64::consts::PI;
        vec![
            [outer, middle, inner],
            [outer + pi, pi - middle, inner + pi],
        ]
    };
    let nearest = solutions
        .into_iter()
        .map(|angles| [0, 1, 2].map(|slot| wrapped_near(angles[slot], reference_xyz[slot])))
        .min_by(|a, b| {
            let apart = |angles: &Vec3| -> f64 {
                (0..3)
                    .map(|slot| (angles[slot] - reference_xyz[slot]).abs())
                    .sum()
            };
            apart(a).total_cmp(&apart(b))
        })
        .unwrap();
    let mut angles = [0.0; 3];
    for (slot, &axis) in axes.iter().enumerate() {
        angles[axis] = sign * nearest[slot];
    }
    angles
}

/// A joint's `Position`: its `Vector3Curve` and the `FloatCurve` of each
/// axis it has.
#[derive(Debug, Clone)]
pub struct Position {
    pub curve: Ref,
    pub axes: [Option<(Ref, FloatCurve)>; 3],
}

/// A joint's `Rotation`.
#[derive(Debug, Clone)]
pub enum Rotation {
    Euler {
        curve: Ref,
        axes: [usize; 3],
        angles: [Option<(Ref, FloatCurve)>; 3],
    },
    Quaternion {
        curve: Ref,
        rotation: RotationCurve,
    },
}

/// A joint's folder in a clip.
#[derive(Debug, Clone)]
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub folder: Ref,
    pub position: Option<Position>,
    pub rotation: Option<Rotation>,
}

impl Joint {
    /// Whether any of its curves has a key.
    pub fn is_driven(&self) -> bool {
        let has_axis = |axes: &[Option<(Ref, FloatCurve)>; 3]| {
            axes.iter()
                .flatten()
                .any(|(_, curve)| !curve.keys.is_empty())
        };
        self.position
            .as_ref()
            .is_some_and(|position| has_axis(&position.axes))
            || match &self.rotation {
                Some(Rotation::Euler { angles, .. }) => has_axis(angles),
                Some(Rotation::Quaternion { rotation, .. }) => !rotation.keys.is_empty(),
                None => false,
            }
    }

    /// Its `Transform` at `seconds`: each channel with no key at rest.
    pub fn sample(&self, seconds: f64) -> (Vec3, Mat3) {
        let axis = |axes: &[Option<(Ref, FloatCurve)>; 3], index: usize| {
            axes[index]
                .as_ref()
                .and_then(|(_, curve)| curve.sample(seconds))
                .unwrap_or(0.0)
        };
        let translation = self.position.as_ref().map_or([0.0; 3], |position| {
            [0, 1, 2].map(|at| axis(&position.axes, at))
        });
        let rotation = match &self.rotation {
            Some(Rotation::Euler { axes, angles, .. }) => {
                euler_turn(*axes, &[0, 1, 2].map(|at| axis(angles, at)))
            }
            Some(Rotation::Quaternion { rotation, .. }) => {
                math::mat_from_quat(&rotation.sample(seconds).unwrap_or(math::NO_TURN))
            }
            None => math::IDENTITY,
        };
        (translation, rotation)
    }
}

/// A face control's curve: a `FloatCurve` in a `FaceControls` Folder under
/// a joint's.
#[derive(Debug, Clone)]
pub struct FaceCurve {
    pub joint: usize,
    pub name: String,
    pub curve: Ref,
    pub values: FloatCurve,
}

/// A `CurveAnimation` as its curves give it.
#[derive(Debug, Clone)]
pub struct Clip {
    pub name: String,
    pub is_looped: bool,
    pub priority: Priority,
    pub joints: Vec<Joint>,
    /// The `FaceControls` Folder under each joint's that has one.
    pub face_folders: Vec<(usize, Ref)>,
    pub faces: Vec<FaceCurve>,
    /// Every key's time, in ticks.
    pub times: Vec<u32>,
}

/// A curve instance's `ValuesAndTimes`, empty where it has none.
fn values_and_times(instance: &Instance) -> anyhow::Result<&[u8]> {
    match instance.properties.get(&"ValuesAndTimes".into()) {
        Some(Variant::BinaryString(bytes)) => Ok(bytes.as_ref()),
        None => Ok(&[]),
        Some(_) => bail!("its ValuesAndTimes isn't a BinaryString"),
    }
}

/// A `FloatCurve`'s keys, none where it has no `ValuesAndTimes`.
fn float_of(instance: &Instance) -> anyhow::Result<FloatCurve> {
    let bytes = values_and_times(instance)?;
    if bytes.is_empty() {
        return Ok(FloatCurve::default());
    }
    read_float(bytes).with_context(|| format!("{}'s ValuesAndTimes", instance.name))
}

/// The `FloatCurve`s `X`, `Y` and `Z` under a `Vector3Curve` or an
/// `EulerRotationCurve`.
fn axes_of(dom: &WeakDom, instance: &Instance) -> anyhow::Result<[Option<(Ref, FloatCurve)>; 3]> {
    let mut axes = [None, None, None];
    for &child in instance.children() {
        let curve = dom.get_by_ref(child).unwrap();
        let axis = ["X", "Y", "Z"].iter().position(|name| *name == curve.name);
        let Some(axis) = axis.filter(|_| curve.class == "FloatCurve") else {
            bail!(
                "{} holds the {} {}, where only FloatCurves X, Y and Z are read",
                instance.name,
                curve.class,
                curve.name
            );
        };
        ensure!(
            axes[axis].is_none(),
            "{} holds more than one {}",
            instance.name,
            curve.name
        );
        axes[axis] = Some((child, float_of(curve)?));
    }
    Ok(axes)
}

/// Reads a `CurveAnimation` laid out as the joints of a rig (see the
/// module's documentation). The error says what isn't.
pub fn from_instance(dom: &WeakDom, animation: &Instance) -> anyhow::Result<Clip> {
    let priority = model::enum_value(animation, "Priority")?;
    let mut clip = Clip {
        name: animation.name.clone(),
        is_looped: model::boolean(animation, "Loop")?,
        priority: Priority::from_value(priority.into())
            .with_context(|| format!("Priority {priority} is not an AnimationPriority"))?,
        joints: Vec::new(),
        face_folders: Vec::new(),
        faces: Vec::new(),
        times: Vec::new(),
    };
    for &child in animation.children() {
        let instance = dom.get_by_ref(child).unwrap();
        match instance.class.as_str() {
            "Folder" => read_joint(dom, child, None, &mut clip)?,
            // The editor saves the rig's `AnimationRigData` in every clip:
            // it stays in the stored clip, as a sequence's does.
            "MarkerCurve" | "AnimationRigData" => {}
            class => bail!(
                "it holds the {class} {} at its top, where a joint's Folder, a MarkerCurve or an \
                 AnimationRigData is read",
                instance.name
            ),
        }
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(joint) = clip
        .joints
        .iter()
        .find(|joint| !seen.insert(joint.name.as_str()))
    {
        bail!("it has more than one joint {}", joint.name);
    }
    for joint in &clip.joints {
        if let Some(position) = &joint.position {
            for (_, curve) in position.axes.iter().flatten() {
                clip.times.extend(curve.keys.iter().map(|key| key.time));
            }
        }
        match &joint.rotation {
            Some(Rotation::Euler { angles, .. }) => {
                for (_, curve) in angles.iter().flatten() {
                    clip.times.extend(curve.keys.iter().map(|key| key.time));
                }
            }
            Some(Rotation::Quaternion { rotation, .. }) => {
                clip.times.extend(rotation.keys.iter().map(|key| key.time));
            }
            None => {}
        }
    }
    for face in &clip.faces {
        clip.times
            .extend(face.values.keys.iter().map(|key| key.time));
    }
    clip.times.sort_unstable();
    clip.times.dedup();
    ensure!(!clip.times.is_empty(), "none of its curves has a key");
    Ok(clip)
}

fn read_joint(
    dom: &WeakDom,
    referent: Ref,
    parent: Option<usize>,
    clip: &mut Clip,
) -> anyhow::Result<()> {
    let folder = dom.get_by_ref(referent).unwrap();
    let index = clip.joints.len();
    clip.joints.push(Joint {
        name: folder.name.clone(),
        parent,
        folder: referent,
        position: None,
        rotation: None,
    });
    for &child in folder.children() {
        let instance = dom.get_by_ref(child).unwrap();
        let joint = &mut clip.joints[index];
        match (instance.class.as_str(), instance.name.as_str()) {
            ("Vector3Curve", "Position") => {
                ensure!(
                    joint.position.is_none(),
                    "{} has more than one Position",
                    folder.name
                );
                joint.position = Some(Position {
                    curve: child,
                    axes: axes_of(dom, instance)?,
                });
            }
            ("EulerRotationCurve", "Rotation") => {
                ensure!(
                    joint.rotation.is_none(),
                    "{} has more than one Rotation",
                    folder.name
                );
                let order = model::enum_value(instance, "RotationOrder")?;
                joint.rotation = Some(Rotation::Euler {
                    curve: child,
                    axes: order_axes(order).with_context(|| {
                        format!("{}'s RotationOrder {order} isn't known", folder.name)
                    })?,
                    angles: axes_of(dom, instance)?,
                });
            }
            ("RotationCurve", "Rotation") => {
                ensure!(
                    joint.rotation.is_none(),
                    "{} has more than one Rotation",
                    folder.name
                );
                let bytes = values_and_times(instance)?;
                let rotation = if bytes.is_empty() {
                    RotationCurve::default()
                } else {
                    read_rotation(bytes)
                        .with_context(|| format!("{}'s Rotation's ValuesAndTimes", folder.name))?
                };
                joint.rotation = Some(Rotation::Quaternion {
                    curve: child,
                    rotation,
                });
            }
            ("Folder", sequence::FACE_CONTROLS) => {
                clip.face_folders.push((index, child));
                for &control in instance.children() {
                    let curve = dom.get_by_ref(control).unwrap();
                    ensure!(
                        curve.class == "FloatCurve",
                        "{}'s {} holds the {} {}, where only FloatCurves are read",
                        folder.name,
                        sequence::FACE_CONTROLS,
                        curve.class,
                        curve.name
                    );
                    ensure!(
                        !clip
                            .faces
                            .iter()
                            .any(|face| face.joint == index && face.name == curve.name),
                        "{}'s {} holds more than one {}",
                        folder.name,
                        sequence::FACE_CONTROLS,
                        curve.name
                    );
                    clip.faces.push(FaceCurve {
                        joint: index,
                        name: curve.name.clone(),
                        curve: control,
                        values: float_of(curve)?,
                    });
                }
            }
            ("Folder", _) => read_joint(dom, child, Some(index), clip)?,
            ("MarkerCurve", _) => {}
            (class, name) => bail!(
                "{} holds the {class} {name}, where a Vector3Curve Position, an \
                 EulerRotationCurve or RotationCurve Rotation, a joint's Folder, a {} Folder or a \
                 MarkerCurve is read",
                folder.name,
                sequence::FACE_CONTROLS
            ),
        }
    }
    Ok(())
}

impl Clip {
    /// Its length in seconds: its last key's time.
    pub fn length(&self) -> f64 {
        f64::from(*self.times.last().unwrap()) / f64::from(TICKS_PER_SECOND)
    }

    /// The lowest of `FRAME_RATES` with every key on a frame, or else the
    /// highest, at whose frames the take plays the curves between them.
    pub fn frame_rate(&self) -> u32 {
        FRAME_RATES
            .into_iter()
            .find(|&rate| {
                let ticks = TICKS_PER_SECOND / rate;
                self.times.iter().all(|time| time % ticks == 0)
            })
            .unwrap_or(FRAME_RATES[FRAME_RATES.len() - 1])
    }

    /// A key's time, in ticks, on no frame of any of `FRAME_RATES`, the
    /// highest's frames being 4 ticks apart: the first, where there is one.
    pub fn off_frame_tick(&self) -> Option<u32> {
        let ticks = TICKS_PER_SECOND / FRAME_RATES[FRAME_RATES.len() - 1];
        self.times.iter().copied().find(|time| time % ticks != 0)
    }

    /// Whether its joints' folders are the bones `bone` knows, nested as
    /// they are: `bone` gives a bone's parent bone's name by its name, or
    /// `None` for no bone of that name. The error says which folder isn't.
    pub fn check_joints(
        &self,
        bone: &dyn Fn(&str) -> Option<Option<String>>,
    ) -> anyhow::Result<()> {
        for joint in &self.joints {
            let Some(bone_parent) = bone(&joint.name) else {
                bail!(
                    "its folder {} is no joint of its rig: the rig has no bone of that name",
                    joint.name
                );
            };
            let folder_parent = joint.parent.map(|parent| self.joints[parent].name.as_str());
            if bone_parent.as_deref() != folder_parent {
                bail!(
                    "its folder {} is under {}, but its joint's bone is under {}",
                    joint.name,
                    folder_parent.map_or("the clip itself".to_owned(), |parent| format!(
                        "the folder {parent}"
                    )),
                    bone_parent.map_or("no bone".to_owned(), |parent| format!("the bone {parent}"))
                );
            }
        }
        Ok(())
    }

    /// The clip as a sequence keyed at every frame at `rate`, each driven
    /// joint and face control at its curves' value there, Linear, so that a
    /// take plays it as the curves do at its frames. A joint whose curves
    /// have no key isn't driven; a joint's pose is under its folder's
    /// parent's.
    ///
    /// The error says why it can't be: it is too long, or has too many
    /// frames of curves for the converter (`MAX_POSES`).
    pub fn to_sequence(&self, rate: u32) -> anyhow::Result<Sequence> {
        let last = (self.length() * f64::from(rate)).round() as usize;
        let driven =
            self.joints.iter().filter(|joint| joint.is_driven()).count() + self.faces.len();
        let poses = (last + 1).saturating_mul(driven);
        ensure!(
            poses <= MAX_POSES,
            "it is {} frames of {driven} curved joints and face controls at {rate} frames a \
             second, {poses} poses, and at most {MAX_POSES} are converted",
            last + 1
        );
        let times: Vec<f64> = (0..=last)
            .map(|frame| frame as f64 / f64::from(rate))
            .collect();
        let all: Vec<usize> = (0..times.len()).collect();
        let poses: Vec<Vec<Option<Pose>>> = self
            .joints
            .iter()
            .map(|joint| {
                if !joint.is_driven() {
                    return vec![None; times.len()];
                }
                times
                    .iter()
                    .map(|&time| {
                        let (translation, rotation) = joint.sample(time);
                        Some(Pose {
                            translation,
                            rotation: math::quat_from_mat(&rotation),
                            weight: 1.0,
                            style: sequence::LINEAR,
                            direction: sequence::IN,
                        })
                    })
                    .collect()
            })
            .collect();
        let keys = self
            .joints
            .iter()
            .map(|joint| {
                if joint.is_driven() {
                    all.clone()
                } else {
                    Vec::new()
                }
            })
            .collect();
        let faces = self
            .faces
            .iter()
            .map(|face| {
                let entries: Vec<Option<FaceKey>> = times
                    .iter()
                    .map(|&time| {
                        face.values.sample(time).map(|value| FaceKey {
                            value,
                            weight: 1.0,
                            style: sequence::LINEAR,
                            direction: sequence::IN,
                        })
                    })
                    .collect();
                let keys = (0..entries.len())
                    .filter(|&at| entries[at].is_some())
                    .collect();
                Face {
                    pose: face.joint,
                    name: face.name.clone(),
                    entries,
                    keys,
                }
            })
            .collect();
        Ok(Sequence {
            name: self.name.clone(),
            is_looped: self.is_looped,
            priority: self.priority,
            play_times: times.clone(),
            times,
            names: self.joints.iter().map(|joint| joint.name.clone()).collect(),
            parents: self.joints.iter().map(|joint| joint.parent).collect(),
            poses,
            keys,
            is_nlerp: false,
            faces,
        })
    }
}

/// Reads the `CurveAnimation` a model file holds, the first instance in it,
/// with the model.
pub fn read(data: &[u8]) -> anyhow::Result<(WeakDom, Clip)> {
    let dom = model::read(data)?;
    let animation = dom
        .root()
        .children()
        .first()
        .and_then(|&referent| dom.get_by_ref(referent))
        .filter(|instance| instance.class == "CurveAnimation")
        .context("The file holds no CurveAnimation")?;
    let clip = from_instance(&dom, animation)?;
    Ok((dom, clip))
}

pub fn binary(bytes: Vec<u8>) -> Variant {
    Variant::BinaryString(BinaryString::from(bytes))
}

/// The most samples a fitted segment spans: each key's search stops there.
const MAX_SPAN: usize = 1024;
/// How many samples past the last that fitted a segment's search looks on.
const LOOKAHEAD: usize = 16;

/// A `FloatCurve` that plays `values`, one a frame at `fps` from 0, within
/// `tolerance` at each, as Roblox plays it: Linear keys, or Cubic ones where
/// a spline reaches further, each key's tangents fitted to the frames
/// between. A key's value and tangents are float32 and its time a whole
/// tick, as `ValuesAndTimes` holds them.
pub fn fit_float(values: &[f64], fps: f64, tolerance: f64) -> FloatCurve {
    let tick = |sample: usize| (sample as f64 * f64::from(TICKS_PER_SECOND) / fps).round() as u32;
    let mut keys: Vec<FloatKey> = Vec::new();
    let mut left: Option<f32> = None;
    let mut start = 0;
    let count = values.len();
    loop {
        let flags_left = left.map_or(0, |_| LEFT_SET);
        let key = |interpolation, right: Option<f32>, slope: f32| FloatKey {
            time: tick(start),
            interpolation,
            flags: flags_left | right.map_or(0, |_| RIGHT_SET),
            value: values[start] as f32,
            // A tangent that isn't set is stored as Studio stores it: the
            // other tangent where that is set, else 0 on a Cubic key and the
            // slope of its segment on a Linear one. It plays as 0 either way.
            left: left
                .or(right)
                .unwrap_or(if interpolation == Interpolation::Cubic {
                    0.0
                } else {
                    slope
                }),
            right: right.or(left).unwrap_or(slope),
        };
        if start + 1 >= count {
            keys.push(key(Interpolation::Linear, None, 0.0));
            break;
        }
        let mut best: (usize, Option<(f32, f32)>) = (start + 1, None);
        let mut misses = 0;
        for end in start + 1..count.min(start + MAX_SPAN + 1) {
            if fits_linear(values, start, end, tolerance) {
                best = (end, None);
                misses = 0;
            } else if let Some(tangents) = fit_cubic(values, start, end, fps, tolerance) {
                best = (end, Some(tangents));
                misses = 0;
            } else {
                misses += 1;
                if misses > LOOKAHEAD {
                    break;
                }
            }
        }
        let (end, tangents) = best;
        let span = (end - start) as f64 / fps;
        let slope =
            ((f64::from(values[end] as f32) - f64::from(values[start] as f32)) / span) as f32;
        match tangents {
            None => keys.push(key(Interpolation::Linear, None, slope)),
            Some((right, into)) => {
                keys.push(key(Interpolation::Cubic, Some(right), slope));
                left = Some(into);
                start = end;
                continue;
            }
        }
        left = None;
        start = end;
    }
    FloatCurve { keys }
}

fn fits_linear(values: &[f64], start: usize, end: usize, tolerance: f64) -> bool {
    let (a, b) = (
        f64::from(values[start] as f32),
        f64::from(values[end] as f32),
    );
    (start..=end).all(|at| {
        let alpha = (at - start) as f64 / (end - start) as f64;
        (a + (b - a) * alpha - values[at]).abs() <= tolerance
    })
}

/// The right tangent leaving `start` and left tangent reaching `end`, a
/// second, of the spline between them nearest the frames between, by least
/// squares, where it plays each within `tolerance`.
fn fit_cubic(
    values: &[f64],
    start: usize,
    end: usize,
    fps: f64,
    tolerance: f64,
) -> Option<(f32, f32)> {
    let (a, b) = (
        f64::from(values[start] as f32),
        f64::from(values[end] as f32),
    );
    let steps = (end - start) as f64;
    let span = steps / fps;
    let (mut s11, mut s12, mut s22, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (step, value) in values[start + 1..end].iter().enumerate() {
        let alpha = (step + 1) as f64 / steps;
        let (a2, a3) = (alpha * alpha, alpha * alpha * alpha);
        let h1 = a3 - 2.0 * a2 + alpha;
        let h3 = a3 - a2;
        let residual = value - (2.0 * a3 - 3.0 * a2 + 1.0) * a - (-2.0 * a3 + 3.0 * a2) * b;
        s11 += h1 * h1;
        s12 += h1 * h3;
        s22 += h3 * h3;
        r1 += h1 * residual;
        r2 += h3 * residual;
    }
    let determinant = s11 * s22 - s12 * s12;
    let (out, into) = if determinant.abs() > 1e-12 {
        (
            (r1 * s22 - r2 * s12) / determinant,
            (r2 * s11 - r1 * s12) / determinant,
        )
    } else {
        let norm = s11 + s22;
        if norm <= 0.0 {
            return None;
        }
        // One frame between: the least tangents through it.
        let scale = (r1 + r2) / norm / 2.0;
        (scale, scale)
    };
    let right = (out / span) as f32;
    let left = (into / span) as f32;
    if !right.is_finite() || !left.is_finite() {
        return None;
    }
    let from = FloatKey {
        time: 0,
        interpolation: Interpolation::Cubic,
        flags: RIGHT_SET,
        value: a as f32,
        left: 0.0,
        right,
    };
    let to = FloatKey {
        flags: LEFT_SET,
        value: b as f32,
        left,
        ..from
    };
    (start..=end)
        .all(|at| {
            let alpha = (at - start) as f64 / steps;
            (segment(&from, &to, alpha, span) - values[at]).abs() <= tolerance
        })
        .then_some((right, left))
}

/// A `RotationCurve` of Linear keys, each a turn slerped to the next, that
/// plays `turns`, one a frame at `fps` from 0, within `tolerance` radians at
/// each. Each key's byte is Linear with no tangent set, its tangents stored
/// 0.
pub fn fit_rotation(turns: &[Quat], fps: f64, tolerance: f64) -> RotationCurve {
    let tick = |sample: usize| (sample as f64 * f64::from(TICKS_PER_SECOND) / fps).round() as u32;
    let stored = |turn: &Quat| {
        let [w, x, y, z] = *turn;
        [x as f32, y as f32, z as f32, w as f32]
    };
    let key = |sample: usize| RotationKey {
        time: tick(sample),
        byte: Interpolation::Linear.bits(),
        rotation: stored(&turns[sample]),
        left: 0.0,
        right: 0.0,
    };
    let mut keys = Vec::new();
    let mut start = 0;
    while start + 1 < turns.len() {
        let from = key(start).quat();
        let mut best = start + 1;
        let mut misses = 0;
        for end in start + 1..turns.len().min(start + MAX_SPAN + 1) {
            let to = key(end).quat();
            let fits = (start..=end).all(|at| {
                let alpha = (at - start) as f64 / (end - start) as f64;
                math::angle_between(&slerp(&from, &to, alpha), &turns[at]) <= tolerance
            });
            if fits {
                best = end;
                misses = 0;
            } else {
                misses += 1;
                if misses > LOOKAHEAD {
                    break;
                }
            }
        }
        keys.push(key(start));
        start = best;
    }
    keys.push(key(start));
    // Each key on the side of the one before: Roblox slerps the shorter way
    // round, so this plays the same, but the curve's keys read as a path.
    for at in 1..keys.len() {
        let before = keys[at - 1].quat();
        if math::dot(&before, &keys[at].quat()) < 0.0 {
            keys[at].rotation = keys[at].rotation.map(|value| -value);
        }
    }
    RotationCurve { keys }
}
