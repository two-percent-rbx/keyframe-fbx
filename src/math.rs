//! The little linear algebra the conversion needs, in f64.

use std::f64::consts::PI;

pub type Vec3 = [f64; 3];
/// A 3x3 matrix by rows, for column vectors.
pub type Mat3 = [[f64; 3]; 3];
/// A unit quaternion, `[w, x, y, z]`.
pub type Quat = [f64; 4];

pub const IDENTITY: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
/// The quaternion of no rotation.
pub const NO_TURN: Quat = [1.0, 0.0, 0.0, 0.0];

pub fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for (row, out_row) in out.iter_mut().enumerate() {
        for (col, value) in out_row.iter_mut().enumerate() {
            *value = (0..3).map(|i| a[row][i] * b[i][col]).sum();
        }
    }
    out
}

pub fn mul_vec(a: &Mat3, v: &Vec3) -> Vec3 {
    [0, 1, 2].map(|row| (0..3).map(|i| a[row][i] * v[i]).sum())
}

pub fn transpose(a: &Mat3) -> Mat3 {
    [0, 1, 2].map(|row| [0, 1, 2].map(|col| a[col][row]))
}

pub fn sub(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn lerp(a: &Vec3, b: &Vec3, alpha: f64) -> Vec3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * alpha)
}

pub fn length(v: &Vec3) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// The right-handed turn of `degrees` about the axis `axis` (0 X, 1 Y, 2 Z).
pub fn axis_rotation(axis: usize, degrees: f64) -> Mat3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    match axis {
        0 => [[1.0, 0.0, 0.0], [0.0, cos, -sin], [0.0, sin, cos]],
        1 => [[cos, 0.0, sin], [0.0, 1.0, 0.0], [-sin, 0.0, cos]],
        _ => [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// Euler angles in degrees, applied in `order`, first axis first, so the
/// order `[0, 1, 2]` (XYZ) is `Rz * Ry * Rx`.
pub fn euler(order: [usize; 3], degrees: &Vec3) -> Mat3 {
    order.iter().fold(IDENTITY, |rotation, &axis| {
        mul(&axis_rotation(axis, degrees[axis]), &rotation)
    })
}

pub fn quat_from_mat(m: &Mat3) -> Quat {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            0.25 * s,
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [
            (m[2][1] - m[1][2]) / s,
            0.25 * s,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [
            (m[0][2] - m[2][0]) / s,
            (m[0][1] + m[1][0]) / s,
            0.25 * s,
            (m[1][2] + m[2][1]) / s,
        ]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [
            (m[1][0] - m[0][1]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            0.25 * s,
        ]
    };
    normalize(&q)
}

fn normalize(q: &Quat) -> Quat {
    let len = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| x / len)
}

pub fn dot(a: &Quat, b: &Quat) -> f64 {
    (0..4).map(|i| a[i] * b[i]).sum()
}

/// `b`, or its negation, whichever is on `a`'s side (their dot product not
/// negative).
pub fn same_side(a: &Quat, b: &Quat) -> Quat {
    if dot(a, b) < 0.0 { b.map(|x| -x) } else { *b }
}

/// The rotation vector, the axis times the angle, that Roblox's normal path
/// reads a key's matrix as. `m` holds the CFrame's float32 entries. The read
/// is G3D's `Matrix3::toAxisAngle` in single precision: the angle is from the
/// trace alone, so it's coarse where the cosine is flat (near no turn and near
/// half a turn), and the axis is from the differences across the diagonal.
/// At half a turn the axis is from the diagonal instead and isn't made unit.
pub fn axis_angle(m: &Mat3) -> Vec3 {
    let cosine = trace_cosine(m);
    if cosine >= 1.0 {
        return [0.0; 3];
    }
    if cosine > -1.0 {
        let axis = [m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]];
        let length = length(&axis);
        if length == 0.0 {
            return [0.0; 3];
        }
        let angle = f64::from(cosine).acos();
        return axis.map(|value| value / length * angle);
    }
    let half = |larger: f64, others: f64| 0.5 * (larger - others + 1.0).max(0.0).sqrt();
    let axis = if m[0][0] >= m[1][1] && m[0][0] >= m[2][2] {
        let x = half(m[0][0], m[1][1] + m[2][2]);
        [x, 0.5 * m[0][1] / x, 0.5 * m[0][2] / x]
    } else if m[1][1] >= m[2][2] {
        let y = half(m[1][1], m[0][0] + m[2][2]);
        [0.5 * m[0][1] / y, y, 0.5 * m[1][2] / y]
    } else {
        let z = half(m[2][2], m[0][0] + m[1][1]);
        [0.5 * m[0][2] / z, 0.5 * m[1][2] / z, z]
    };
    axis.map(|value| value * PI)
}

/// The cosine of the angle `axis_angle` reads from a matrix of float32
/// entries: half of its trace less one, worked out in single precision.
pub fn trace_cosine(m: &Mat3) -> f32 {
    let diagonal = [0, 1, 2].map(|index| m[index][index] as f32);
    0.5 * ((diagonal[0] + diagonal[1]) + diagonal[2] - 1.0)
}

/// A rotation vector, and the same rotation turned the other way round its
/// axis: its angle less a whole turn.
pub fn both_ways(vector: &Vec3) -> [Vec3; 2] {
    let angle = length(vector);
    if angle == 0.0 {
        return [*vector; 2];
    }
    [
        *vector,
        vector.map(|value| value / angle * (angle - 2.0 * PI)),
    ]
}

/// The rotation vectors Roblox's normal path lerps between two keys, each
/// given both ways. The key that turns further goes the other way when that
/// brings the two nearer, so a turn past half a turn keeps going.
pub fn nearer_ways(from: &[Vec3; 2], to: &[Vec3; 2]) -> (Vec3, Vec3) {
    let apart = |a: &Vec3, b: &Vec3| length(&sub(a, b));
    let squared = |v: &Vec3| v.iter().map(|x| x * x).sum::<f64>();
    let [from, from_other] = *from;
    let [to, to_other] = *to;
    if squared(&from) >= squared(&to) {
        if apart(&from_other, &to) < apart(&from, &to) {
            return (from_other, to);
        }
    } else if apart(&from, &to_other) < apart(&from, &to) {
        return (from, to_other);
    }
    (from, to)
}

/// The rotation as its axis times its angle. The angle is `2 atan2(|xyz|, w)`,
/// so a quaternion with `w` below 0 gives an angle past 180 degrees.
pub fn rotation_vector(q: &Quat) -> Vec3 {
    let [w, x, y, z] = *q;
    let sin = (x * x + y * y + z * z).sqrt();
    if sin < 1e-12 {
        return [0.0; 3];
    }
    let scale = 2.0 * sin.atan2(w) / sin;
    [x * scale, y * scale, z * scale]
}

pub fn from_rotation_vector(v: &Vec3) -> Quat {
    let angle = length(v);
    if angle < 1e-12 {
        return NO_TURN;
    }
    let (sin, cos) = (angle / 2.0).sin_cos();
    let scale = sin / angle;
    [cos, v[0] * scale, v[1] * scale, v[2] * scale]
}

/// Blends two quaternions straight, then normalises.
pub fn nlerp(a: &Quat, b: &Quat, alpha: f64) -> Quat {
    normalize(&[0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * alpha))
}

/// The angle in radians of the turn from one rotation to the other, NaN when
/// either holds one: `min` would drop it and measure no turn at all.
pub fn angle_between(a: &Quat, b: &Quat) -> f64 {
    let cosine = dot(a, b).abs();
    if cosine >= 1.0 {
        return 0.0;
    }
    2.0 * cosine.acos()
}

pub fn mat_from_quat(q: &Quat) -> Mat3 {
    let [w, x, y, z] = *q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// The inverse of a matrix that need not be a rotation, as a CFrame's
/// float32 entries are not quite one.
pub fn inverse(m: &Mat3) -> Mat3 {
    let cofactor = |row: usize, col: usize| {
        let (r0, r1) = ((row + 1) % 3, (row + 2) % 3);
        let (c0, c1) = ((col + 1) % 3, (col + 2) % 3);
        m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
    };
    let determinant: f64 = (0..3).map(|col| m[0][col] * cofactor(0, col)).sum();
    [0, 1, 2].map(|row| [0, 1, 2].map(|col| cofactor(col, row) / determinant))
}

/// The XYZ Euler angles in degrees of a rotation, the inverse of `euler`
/// with the order `[0, 1, 2]`, nearest `previous` where given as Blender
/// picks them: of the matrix's two solutions, each moved by whole turns
/// towards `previous`, the one nearer it.
pub fn euler_xyz(m: &Mat3, previous: Option<&Vec3>) -> Vec3 {
    let (first, second) = euler_xyz_radians(m);
    let Some(previous) = previous else {
        return first.map(f64::to_degrees);
    };
    let previous = previous.map(f64::to_radians);
    let first = compatible_euler(first, &previous);
    let second = compatible_euler(second, &previous);
    let apart = |angles: &Vec3| -> f64 { (0..3).map(|i| (angles[i] - previous[i]).abs()).sum() };
    let nearer = if apart(&first) > apart(&second) {
        second
    } else {
        first
    };
    nearer.map(f64::to_degrees)
}

/// The two solutions of a rotation's XYZ Euler angles in degrees, as
/// Blender's `mat3_normalized_to_eul2` gives them: the first with its Y
/// angle within a quarter turn, the second its X and Z half a turn on and
/// its Y the first's reflected about a quarter turn, each angle within half
/// a turn. Near the gimbal lock both are the one solution with no Z angle.
pub fn euler_xyz_solutions(m: &Mat3) -> [Vec3; 2] {
    let (first, second) = euler_xyz_radians(m);
    [first, second].map(|angles| angles.map(f64::to_degrees))
}

fn euler_xyz_radians(m: &Mat3) -> (Vec3, Vec3) {
    let cy = m[0][0].hypot(m[1][0]);
    if cy > 16.0 * f64::from(f32::EPSILON) {
        (
            [
                m[2][1].atan2(m[2][2]),
                (-m[2][0]).atan2(cy),
                m[1][0].atan2(m[0][0]),
            ],
            [
                (-m[2][1]).atan2(-m[2][2]),
                (-m[2][0]).atan2(-cy),
                (-m[1][0]).atan2(-m[0][0]),
            ],
        )
    } else {
        let only = [(-m[1][2]).atan2(m[1][1]), (-m[2][0]).atan2(cy), 0.0];
        (only, only)
    }
}

/// Blender's `compatible_eul`: each angle moved by whole turns towards the
/// previous one, and an angle more than half a turn from it turned once more
/// where the other two are near theirs.
fn compatible_euler(mut angles: Vec3, previous: &Vec3) -> Vec3 {
    const PI_THRESHOLD: f64 = 5.1;
    let mut apart = [0.0; 3];
    for axis in 0..3 {
        apart[axis] = angles[axis] - previous[axis];
        if apart[axis] > PI_THRESHOLD {
            angles[axis] -= ((apart[axis] / (2.0 * PI)) + 0.5).floor() * 2.0 * PI;
            apart[axis] = angles[axis] - previous[axis];
        } else if apart[axis] < -PI_THRESHOLD {
            angles[axis] += ((-apart[axis] / (2.0 * PI)) + 0.5).floor() * 2.0 * PI;
            apart[axis] = angles[axis] - previous[axis];
        }
    }
    for axis in 0..3 {
        let others = [(axis + 1) % 3, (axis + 2) % 3];
        if apart[axis].abs() > 3.2 && others.iter().all(|&other| apart[other].abs() < 1.6) {
            angles[axis] -= apart[axis].signum() * 2.0 * PI;
        }
    }
    angles
}

pub fn add(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(v: &Vec3, by: f64) -> Vec3 {
    v.map(|value| value * by)
}

pub fn cross(a: &Vec3, b: &Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn dot3(a: &Vec3, b: &Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `v` made unit, or `None` when it has no length to speak of.
pub fn normalize3(v: &Vec3) -> Option<Vec3> {
    let length = length(v);
    (length > 1e-12 && length.is_finite()).then(|| scale(v, 1.0 / length))
}

pub fn determinant(m: &Mat3) -> f64 {
    dot3(&m[0], &cross(&m[1], &m[2]))
}

/// A matrix's columns, which are where it takes the axes.
pub fn column(m: &Mat3, col: usize) -> Vec3 {
    [m[0][col], m[1][col], m[2][col]]
}

pub fn from_columns(columns: [Vec3; 3]) -> Mat3 {
    [0, 1, 2].map(|row| [0, 1, 2].map(|col| columns[col][row]))
}

/// The rotation nearest a matrix of rotation and scale, found by making its
/// columns unit and square to the first two, as Gram-Schmidt does. The third
/// column is the cross of the first two, so a mirroring matrix gives the
/// rotation it mirrors after. `None` when the matrix flattens an axis.
pub fn rotation_of(m: &Mat3) -> Option<Mat3> {
    let x = normalize3(&column(m, 0))?;
    let y = column(m, 1);
    let y = normalize3(&sub(&y, &scale(&x, dot3(&x, &y))))?;
    Some(from_columns([x, y, cross(&x, &y)]))
}

/// An affine transform: a linear map, then a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub linear: Mat3,
    pub translation: Vec3,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        linear: IDENTITY,
        translation: [0.0; 3],
    };

    /// `self * other`: `other` given in this transform's space.
    pub fn mul(&self, other: &Affine) -> Affine {
        Affine {
            linear: mul(&self.linear, &other.linear),
            translation: self.apply(&other.translation),
        }
    }

    pub fn apply(&self, point: &Vec3) -> Vec3 {
        add(&mul_vec(&self.linear, point), &self.translation)
    }
}

/// A rigid transform: a rotation, then a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub rotation: Mat3,
    pub position: Vec3,
}

impl Frame {
    pub const IDENTITY: Frame = Frame {
        rotation: IDENTITY,
        position: [0.0; 3],
    };

    /// `self * other`: `other` given in this frame's space.
    pub fn mul(&self, other: &Frame) -> Frame {
        let moved = mul_vec(&self.rotation, &other.position);
        Frame {
            rotation: mul(&self.rotation, &other.rotation),
            position: [0, 1, 2].map(|i| self.position[i] + moved[i]),
        }
    }

    pub fn inverse(&self) -> Frame {
        let rotation = inverse(&self.rotation);
        Frame {
            rotation,
            position: mul_vec(&rotation, &self.position).map(|value| -value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn assert_mat_eq(a: &Mat3, b: &Mat3) {
        for row in 0..3 {
            for col in 0..3 {
                assert!((a[row][col] - b[row][col]).abs() < 1e-12, "{a:?} != {b:?}");
            }
        }
    }

    #[test]
    fn xyz_is_z_then_y_then_x() {
        let angles = [10.0, 20.0, 30.0];
        let expected = mul(
            &axis_rotation(2, 30.0),
            &mul(&axis_rotation(1, 20.0), &axis_rotation(0, 10.0)),
        );
        assert_mat_eq(&euler([0, 1, 2], &angles), &expected);
    }

    #[test]
    fn quaternion_round_trip_angle() {
        let a = quat_from_mat(&axis_rotation(1, 0.0));
        let b = quat_from_mat(&axis_rotation(1, 90.0));
        assert!((angle_between(&a, &b) - FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn a_nan_rotation_is_near_nothing() {
        let turn = quat_from_mat(&axis_rotation(1, 90.0));
        let nan = [f64::NAN; 4];
        assert!(angle_between(&turn, &nan).is_nan());
        assert!(angle_between(&nan, &turn).is_nan());
        assert_eq!(angle_between(&turn, &turn.map(|x| x * (1.0 + 1e-9))), 0.0);
    }

    #[test]
    fn rotation_vector_round_trip() {
        let q = quat_from_mat(&mul(&axis_rotation(0, 30.0), &axis_rotation(2, 70.0)));
        assert!(angle_between(&from_rotation_vector(&rotation_vector(&q)), &q) < 1e-7);

        // A negative w is the same turn the long way round.
        let negated = q.map(|x| -x);
        let short = length(&rotation_vector(&q));
        let long = length(&rotation_vector(&negated));
        assert!((short + long - 2.0 * PI).abs() < 1e-12);
    }

    /// Matrices of float32 entries beside the rotation vector Roblox reads
    /// each as, worked out by a Python model of Roblox's playback, which
    /// plays a sequence as measured in Studio.
    #[rustfmt::skip]
    const READS: [([[f32; 3]; 3], Vec3); 10] = [
        // Entries at four places, as old clips hold them: the trace is 3, so
        // it reads as no turn, where its quaternion turns 0.58 degrees.
        (
            [[1.0, -7.7e-3, 3.8e-3], [7.7e-3, 1.0, -5.2e-3], [-3.8e-3, 5.2e-3, 1.0]],
            [0.0, 0.0, 0.0],
        ),
        // 0.03 degrees reads as 0.028, the smallest turn there is.
        (
            [[0.99999994, -0.00025127476, 0.0003351427], [0.00025138003, 0.99999994, -0.00031411715], [-0.00033506373, 0.00031420137, 0.9999999]],
            [0.00029296875855565585, 0.00031250000460257717, 0.00023437499327415743],
        ),
        // 0.1 degrees reads as 0.1009.
        (
            [[0.99999905, -0.00083717273, 0.0011174488], [0.0008383425, 0.9999991, -0.0010467292], [-0.0011165715, 0.0010476649, 0.9999988]],
            [0.0010563140054382118, 0.0011267349078197344, 0.0008450511808648009],
        ),
        // 0.5 degrees reads as 0.50046, by the trace summed in single
        // precision: summed in double it would read 0.50007.
        (
            [[0.9999756, -0.0041741156, 0.005595949], [0.0042033587, 0.9999775, -0.005224224], [-0.0055740164, 0.0052476185, 0.9999707]],
            [0.005240801004785386, 0.0055901876452186935, 0.004192640850437836],
        ),
        // 100 degrees.
        (
            [[0.24886517, -0.022026822, 0.96828765], [0.9233886, 0.30707812, -0.23033993], [-0.29226628, 0.95142937, 0.09676036]],
            [1.047197552173859, 1.1170107311216628, 0.8377580285347677],
        ),
        // 179.9 degrees reads as 179.8991.
        (
            [[-0.27999902, 0.76716167, 0.57711655], [0.76883715, -0.1807991, 0.61335236], [0.57488257, 0.61544675, -0.5391988]],
            [1.8839164348555706, 2.0094822692921275, 1.5071117019690956],
        ),
        // 179.995 degrees reads as 179.9929.
        (
            [[-0.28, 0.7679581, 0.5760558], [0.7680419, -0.18079999, 0.61434764], [0.5759441, 0.61445236, -0.5392]],
            [1.884852754920007, 2.0106193094741616, 1.5078359464665962],
        ),
        // Half a turn, with each entry of the diagonal the largest in turn:
        // the axis is from that entry, and isn't unit.
        (
            [[-0.28, 0.768, 0.576], [0.768, -0.1808, 0.6144], [0.576, 0.6144, -0.5392]],
            [1.8849556066321933, 2.0106193003309234, 1.5079645438224778],
        ),
        (
            [[-0.5392, -0.6144, 0.576], [-0.6144, -0.1808, -0.768], [0.576, -0.768, -0.28]],
            [-1.5079645438224778, 2.0106193003309234, -1.8849556066321933],
        ),
        (
            [[-0.5392, -0.576, -0.6144], [-0.576, -0.28, 0.768], [-0.6144, 0.768, -0.1808]],
            [-1.5079645438224778, 1.8849556066321933, 2.0106193003309234],
        ),
    ];

    #[test]
    fn a_key_is_read_from_its_trace_in_float32() {
        for (rows, expected) in READS {
            let read = axis_angle(&rows.map(|row| row.map(f64::from)));
            assert!(
                length(&sub(&read, &expected)) < 1e-12,
                "{read:?} != {expected:?}"
            );
        }
        // The first turns 0.58 degrees by its quaternion.
        let four_places = READS[0].0.map(|row| row.map(f64::from));
        let turned = angle_between(&quat_from_mat(&four_places), &[1.0, 0.0, 0.0, 0.0]);
        assert!(turned.to_degrees() > 0.5);
    }

    #[test]
    fn the_other_way_is_a_whole_turn_less() {
        let [way, other] = both_ways(&[0.0, 2.0, 0.0]);
        assert_eq!(way, [0.0, 2.0, 0.0]);
        assert!(length(&sub(&other, &[0.0, 2.0 - 2.0 * PI, 0.0])) < 1e-12);
        assert!(angle_between(&from_rotation_vector(&way), &from_rotation_vector(&other)) < 1e-7);
        assert_eq!(both_ways(&[0.0; 3]), [[0.0; 3]; 2]);
    }

    /// Two keys' rotation vectors, how far between them, and the quaternion
    /// Roblox blends there, worked out by `keyframe_sequence.py`.
    #[rustfmt::skip]
    const BLENDS: [(Vec3, Vec3, f64, Quat); 11] = [
        // A roll from 140 degrees to 215, which a matrix holds as 145 the
        // other way, keeps going: the second key goes the other way.
        ([2.443460952792061, 0.0, 0.0], [-2.530727415391778, 0.0, 0.0], 0.5, [0.02181488503456116, 0.9997620270799091, 0.0, 0.0]),
        // From 170 degrees to 230: the first key goes the other way.
        ([2.9670597283903604, 0.0, 0.0], [-2.2689280275926285, 0.0, 0.0], 0.25, [0.04361938736533601, -0.9990482215818578, 0.0, 0.0]),
        // 170 degrees about each of two axes 100 degrees apart: the second
        // goes the other way.
        ([2.9670597283903604, 0.0, 0.0], [-0.5152245148639234, 2.9219834241691234, 0.0], 0.5, [0.3580604493953391, 0.6865310248087197, -0.6328253049253773, 0.0]),
        ([2.9670597283903604, 0.0, 0.0], [-0.5152245148639234, 2.9219834241691234, 0.0], 0.25, [0.31248347693750095, 0.898095697883245, -0.309480522948792, 0.0]),
        // 130 and 125 degrees about those axes, either first: neither goes
        // the other way.
        ([2.2689280275926285, 0.0, 0.0], [-0.37884155504700245, 2.148517223653767, 0.0], 0.5, [0.7548367050624675, 0.4332356312740044, 0.4924717621194665, 0.0]),
        ([2.181661564992912, 0.0, 0.0], [-0.39399521724888253, 2.2344579125999178, 0.0], 0.5, [0.7548367050624675, 0.40975943160372147, 0.5121706326042451, 0.0]),
        // Under a third of a turn.
        ([1.9198621771937625, 0.0, 0.0], [-0.34853423064324224, 1.9766358457614657, 0.0], 0.5, [0.8072747931477758, 0.36725571324671663, 0.46198555111157014, 0.0]),
        // 179 degrees to 181 passes half a turn.
        ([0.0, 0.0, 3.12413936106985], [0.0, 0.0, -3.12413936106985], 0.5, [0.0, 0.0, 0.0, -1.0]),
        // Half a turn, read either way round its axis, to a quarter turn
        // about another: it stays as it was read.
        ([0.0, PI, 0.0], [FRAC_PI_2, 0.0, 0.0], 0.5, [0.6386129801373381, 0.34414341824306555, 0.6882868364861311, 0.0]),
        ([0.0, -PI, 0.0], [FRAC_PI_2, 0.0, 0.0], 0.5, [0.6386129801373381, 0.34414341824306555, -0.6882868364861311, 0.0]),
        // Rest to 170 degrees.
        ([0.0, 0.0, 0.0], [1.7802358370342162, 1.8989182261698307, 1.424188669627373], 0.75, [0.44228869021900125, 0.538123644919613, 0.5739985545809206, 0.4304989159356903]),
    ];

    #[test]
    fn the_key_that_turns_further_goes_the_other_way_when_nearer() {
        for (from, to, alpha, expected) in BLENDS {
            let (from, to) = nearer_ways(&both_ways(&from), &both_ways(&to));
            let blended = from_rotation_vector(&lerp(&from, &to, alpha));
            assert!(
                angle_between(&blended, &expected) < 1e-7,
                "{blended:?} != {expected:?}"
            );
        }
    }

    #[test]
    fn euler_xyz_reverses_euler() {
        for angles in [[10.0, 20.0, 30.0], [-170.0, 80.0, 5.0], [90.0, 0.0, 0.0]] {
            let read = euler_xyz(&euler([0, 1, 2], &angles), None);
            assert_mat_eq(&euler([0, 1, 2], &read), &euler([0, 1, 2], &angles));
        }
        // Past a half turn from the angles before, a turn the same way goes on.
        let near = euler_xyz(
            &euler([0, 1, 2], &[-179.0, 0.0, 0.0]),
            Some(&[178.0, 0.0, 0.0]),
        );
        assert!((near[0] - 181.0).abs() < 1e-9, "{near:?}");
    }

    #[test]
    fn a_frame_and_its_inverse_cancel() {
        let frame = Frame {
            rotation: mul(&axis_rotation(0, 30.0), &axis_rotation(2, 70.0)),
            position: [1.0, -2.0, 0.5],
        };
        let product = frame.mul(&frame.inverse());
        assert_mat_eq(&product.rotation, &IDENTITY);
        assert!(length(&product.position) < 1e-12);
    }

    #[test]
    fn halfway_about_one_axis() {
        let a = quat_from_mat(&axis_rotation(1, 0.0));
        let b = quat_from_mat(&axis_rotation(1, 90.0));
        let expected = quat_from_mat(&axis_rotation(1, 45.0));
        let vector = rotation_vector(&b).map(|x| x * 0.5);
        assert!(angle_between(&from_rotation_vector(&vector), &expected) < 1e-7);
        assert!(angle_between(&nlerp(&a, &b, 0.5), &expected) < 1e-7);
    }
}
