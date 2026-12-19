//! `ValuesAndTimes` read and written as Studio wrote them, curves played as
//! Roblox's documentation has them, Euler angles solved, and the fitters
//! (`docs/mapping.md`, Curve animations, As built (slice 10)).

use super::{
    curves::{
        self, FloatCurve, FloatKey, Interpolation, LEFT_SET, RIGHT_SET, RotationCurve,
        euler_angles, euler_turn, fit_float, fit_rotation, order_axes, read_float, read_rotation,
        write_float, write_rotation,
    },
    math, model,
};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

/// `ValuesAndTimes` as Studio saved them in `TestCurves`, a clip we made
/// in Studio (`docs/mapping.md`, Curve animations).
const FLOAT: &str = "0200000004000000000000000000000000000000000001000000803f00004040000040400203000020400000803e000040bf0200000080bf0000000000000000010000000400000000000000b004000060090000c0120000";
const ROTATION: &str = "01000000020000000d0000000000000000000000000000803f00000000000000000e00000000f304353f00000000f304353f000000000000000001000000020000000000000060090000";
const POSITION_Z: &str = "020000000100000002000000404000000000000000000100000001000000b0040000";
const POSITION_Y: &str = "02000000010000000000000000400000000000000000010000000100000058020000";
const POSITION_X: &str = "020000000100000001000000803f0000000000000000010000000100000000000000";
const EULER_X: &str = "020000000100000001000000003f0000000000000000010000000100000000000000";

#[test]
fn a_float_curve_studio_saved_reads_and_writes_byte_for_byte() {
    let data = bytes(FLOAT);
    let curve = read_float(&data).unwrap();
    let expected = [
        (0, Interpolation::Constant, 0, 0.0, 0.0, 0.0),
        (1200, Interpolation::Linear, 0, 1.0, 3.0, 3.0),
        (
            2400,
            Interpolation::Cubic,
            LEFT_SET | RIGHT_SET,
            2.5,
            0.25,
            -0.75,
        ),
        (4800, Interpolation::Cubic, 0, -1.0, 0.0, 0.0),
    ];
    assert_eq!(curve.keys.len(), expected.len());
    for (key, &(time, interpolation, flags, value, left, right)) in curve.keys.iter().zip(&expected)
    {
        assert_eq!(
            *key,
            FloatKey {
                time,
                interpolation,
                flags,
                value,
                left,
                right
            }
        );
    }
    assert_eq!(write_float(&curve), data);
    for (hex, interpolation, value, time) in [
        (POSITION_Z, Interpolation::Cubic, 3.0, 1200),
        (POSITION_Y, Interpolation::Constant, 2.0, 600),
        (POSITION_X, Interpolation::Linear, 1.0, 0),
        (EULER_X, Interpolation::Linear, 0.5, 0),
    ] {
        let data = bytes(hex);
        let curve = read_float(&data).unwrap();
        assert_eq!(curve.keys.len(), 1);
        let key = curve.keys[0];
        assert_eq!(
            (key.interpolation, key.value, key.time, key.flags),
            (interpolation, value, time, 0)
        );
        assert_eq!(write_float(&curve), data, "{hex}");
    }
    // The empty curve's 16 bytes.
    let empty = FloatCurve::default();
    assert_eq!(
        write_float(&empty),
        bytes("02000000000000000100000000000000")
    );
    assert_eq!(read_float(&write_float(&empty)).unwrap(), empty);
}

#[test]
fn a_rotation_curve_studio_saved_reads_and_writes_byte_for_byte() {
    let data = bytes(ROTATION);
    let curve = read_rotation(&data).unwrap();
    assert_eq!(curve.keys.len(), 2);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let (first, second) = (curve.keys[0], curve.keys[1]);
    assert_eq!(
        (first.time, first.byte, first.rotation),
        (0, 0x0d, [0.0, 0.0, 0.0, 1.0])
    );
    assert_eq!(first.interpolation(), Interpolation::Linear);
    assert_eq!((second.time, second.byte), (2400, 0x0e));
    assert_eq!(second.interpolation(), Interpolation::Cubic);
    assert!((second.rotation[1] - half).abs() < 1e-7 && (second.rotation[3] - half).abs() < 1e-7);
    assert_eq!(write_rotation(&curve), data);
}

#[test]
fn values_and_times_studio_wouldn_t_write_are_refused_not_changed() {
    let mut float = bytes(FLOAT);
    float[0] = 3;
    assert!(
        read_float(&float)
            .unwrap_err()
            .to_string()
            .contains("version 3")
    );
    let mut float = bytes(FLOAT);
    float[8] = 3;
    assert!(read_float(&float).is_err(), "interpolation 3");
    let mut float = bytes(FLOAT);
    float[9] = 4;
    assert!(read_float(&float).is_err(), "a tangent flag not known");
    let mut float = bytes(FLOAT);
    float.push(0);
    assert!(read_float(&float).is_err(), "a byte past the times");
    let float = bytes(FLOAT);
    assert!(read_float(&float[..float.len() - 1]).is_err(), "cut short");

    let mut rotation = bytes(ROTATION);
    rotation[0] = 2;
    assert!(read_rotation(&rotation).is_err(), "version 2");
    // Interpolation 3, and bits above the tangent flags.
    for byte in [0x0f, 0x03, 0x1d, 0x10, 0x8d] {
        let mut rotation = bytes(ROTATION);
        rotation[8] = byte;
        assert!(read_rotation(&rotation).is_err(), "{byte:#04x}");
    }
    let mut rotation = bytes(ROTATION);
    rotation[8] = 0x0c;
    assert_eq!(
        read_rotation(&rotation).unwrap().keys[0].interpolation(),
        Interpolation::Constant
    );
}

#[test]
fn a_float_curve_plays_each_interpolation_as_roblox_documents() {
    let curve = read_float(&bytes(FLOAT)).unwrap();
    let at = |seconds: f64| curve.sample(seconds).unwrap();
    // Constant holds its value to the next key.
    assert_eq!(at(0.0), 0.0);
    assert_eq!(at(0.49), 0.0);
    assert_eq!(at(0.5), 1.0);
    // Linear lerps.
    assert!((at(0.75) - 1.75).abs() < 1e-12);
    assert_eq!(at(1.0), 2.5);
    // Cubic is a Hermite spline of the right tangent, -0.75 a second over
    // the second the segment spans, and the next key's left, not set, so 0.
    let alpha: f64 = 0.5;
    let hermite = (2.0 * alpha.powi(3) - 3.0 * alpha.powi(2) + 1.0) * 2.5
        - (alpha.powi(3) - 2.0 * alpha.powi(2) + alpha) * 0.75
        - (-2.0 * alpha.powi(3) + 3.0 * alpha.powi(2));
    assert!((at(1.5) - hermite).abs() < 1e-12, "{}", at(1.5));
    // Held before the first key and after the last.
    assert_eq!(at(-1.0), 0.0);
    assert_eq!(at(9.0), -1.0);
    assert_eq!(FloatCurve::default().sample(0.0), None);
}

#[test]
fn a_rotation_curve_slerps_and_eases_its_cubic_segment_from_0_to_1() {
    let curve = read_rotation(&bytes(ROTATION)).unwrap();
    let angle_about_y = |seconds: f64| {
        let turn = curve.sample(seconds).unwrap();
        assert!(turn[1].abs() < 1e-7 && turn[3].abs() < 1e-7);
        2.0 * turn[2].atan2(turn[0])
    };
    // The first key is Linear: half way is half the turn.
    assert!((angle_about_y(0.5).to_degrees() - 45.0).abs() < 1e-5);
    assert!((angle_about_y(1.0).to_degrees() - 90.0).abs() < 1e-5);
    let cubic = RotationCurve {
        keys: vec![
            curves::RotationKey {
                byte: 0x0e,
                ..curve.keys[0]
            },
            curve.keys[1],
        ],
    };
    // Cubic with no tangents: the slerp eased 3a² - 2a³.
    let turn = cubic.sample(0.25).unwrap();
    let eased = 3.0 * 0.25f64.powi(2) - 2.0 * 0.25f64.powi(3);
    assert!((2.0 * turn[2].atan2(turn[0]) - eased * std::f64::consts::FRAC_PI_2).abs() < 1e-6);
}

/// `ValuesAndTimes` as the Animation Editor saved them, in a clip we made
/// in our spare place (`docs/mapping.md`, Curve animations, As built (slice
/// 10)), and the probe curves we made there with Luau.
pub mod editor {
    /// An axis the editor doesn't key: no keys, no times.
    pub const EMPTY: &str = "02000000000000000100000000000000";
    /// A waist's X: Linear, Constant, Linear, no tangent set.
    pub const WAIST_X: &str = "0200000003000000010000000000000000000000000000000000000000000000000000000100cdcc4c3e0000000000000000010000000300000000000000b004000060090000";
    /// A waist's Y: a Linear key storing its segment's slope, 1, in tangents
    /// not set; a Cubic key with its right tangent dragged to 5.86 and the
    /// left, not set, storing a mirror of it; a Linear key with its left
    /// set, -3, and the right mirroring it.
    pub const WAIST_Y: &str = "02000000030000000100000000000000803f0000803f02020000003f47abbb4047abbb40010100000000000040c0000040c0010000000300000000000000b004000060090000";
    /// The waist's turn about X, Y and Z, in `RotationOrder` YXZ.
    pub const WAIST_EULER: [&str; 3] = [
        "02000000030000000100000000809999193f9999193f02029999993e00000080000000800101000000006666e6bf6666e6bf010000000300000000000000b004000060090000",
        "0200000003000000010000000000cdcccc3ecdcccc3e0202cdcc4c3e000000000000000001010000003f6666e63f6666e63f010000000300000000000000b004000060090000",
        "0200000003000000010000000080cdcc4c3ecdcc4c3e0202cdcccc3d00000080000000800101000000009a9919bf9a9919bf010000000300000000000000b004000060090000",
    ];
    /// The chest's turn about X, Y and Z, in XYZ.
    pub const CHEST_EULER: [&str; 3] = [
        "0200000003000000010000000080cdcc4c3fcdcc4c3f0202cdcccc3e00000080000000800101000000009a9919c09a9919c0010000000300000000000000b004000060090000",
        "02000000030000000100000000000000000000000000020200000000000000800000008001019a9919bf676666c0676666c0010000000300000000000000b004000060090000",
        "0200000003000000010000000080000000000000000002020000000000000000000000000101cdcc4c3e9a99993f9a99993f010000000300000000000000b004000060090000",
    ];
    /// The neck's turn about X and Y, in XYZ, Linear keys each storing its
    /// segment's slope, 0.2 and -0.3, in tangents not set; Z is empty.
    pub const NECK_EULER: [&str; 3] = [
        "0200000002000000010000000000cccc4c3ecccc4c3e0100cccc4c3e000000000000000001000000020000000000000060090000",
        "020000000200000001009a99993e9a9999be9a9999be010000000000000000000000000001000000020000000000000060090000",
        EMPTY,
    ];
    /// The jaw, under the neck's `FaceControls`.
    pub const JAW: &str = "0200000003000000010000000000cdcccc3fcdcccc3f0202cdcc4c3f00000000000000000101000000009a9999c09a9999c0010000000300000000000000b004000060090000";
    /// A new track's one key: Cubic, no tangent set (`0x02`).
    pub const ARM_TURN: &str = "0100000001000000020000000000000000000000000000803f0000000000000000010000000100000000000000";
    /// Of the clip saved with quaternions: the neck, two Linear keys with
    /// the right tangent set (`0x09`).
    pub const NECK_TURN: &str = "010000000200000009000000005006193e000000001a207d3f0000000000000000097575cc3d000000000000000098b87e3f000000000000000001000000020000000000000060090000";
    /// The chest: Linear with the right set (`0x09`), Cubic with the right
    /// set (`0x0a`), and Linear with both set (`0x0d`), its left 6.
    pub const CHEST_TURN: &str = "0100000003000000090000000000000000000000000000803f00000000000000000af86f4b3e0000000000000000a5e57a3f00000000000000000dd6aff1bcea8c96beb553c33d2658733f0000c04000000000010000000300000000000000b004000060090000";
    /// The waist.
    pub const WAIST_TURN: &str = "0100000003000000090000000000000000000000000000803f00000000000000000a311f1d3ecfb0ba3dd737833ded5a7b3f00000000000000000d0000000078577d3e00000000a50a783f0000c04000000000010000000300000000000000b004000060090000";
    /// The waist's position on X and Y, of the clip saved with quaternions.
    pub const WAIST_X_Q: &str = "0200000003000000010000000000000000000000000002020000000000000000000000000101cdcc4c3e9a99993f9a99993f010000000300000000000000b004000060090000";
    pub const WAIST_Y_Q: &str = "02000000030000000100000000000000803f0000803f02020000003f0000000000000000010100000000000040c0000040c0010000000300000000000000b004000060090000";
    /// The `NamedKeyframeEvent` marker curve, always written, empty here.
    pub const NAMED_KEYFRAME_EVENT: &str = EMPTY;
    /// A marker `spark` at 0.5 seconds.
    pub const HIT: &str = "0200000001000000737061726b000100000001000000b0040000";
    /// The editor's `AnimationRigData`'s `Generic` and `label`.
    pub const RIG_GENERIC: &str = "03000000a9500c407a807c4079a6ae40cc8f943f0000000000000000000000000000803f0000000000000000000000000000";
    pub const RIG_LABEL: &str = "02000000110000000000000000000000020000000b0000000c0000000d0000000e00000010000000110000001200000014000000030000000400000005000000070000000800000009000000";
    /// The clips' `CollectionService` tags, a time each.
    pub const TAG: &str = "1797695059";
    pub const TAG_Q: &str = "1797695165";

    /// Probes made with Luau: identity to 200° about Y over 2 seconds.
    pub const SLERP_200: &str = "01000000020000000d0000000000000000000000000000803f00000000000000000d000000805c1c7cbf00000080d5d0313e0000000000000000010000000200000000000000c0120000";
    /// Identity to 90° about Y over 2 seconds, Cubic, the first key's right
    /// tangent 1.
    pub const CUBIC_R1: &str = "01000000020000000e0000000000000000000000000000803f000000000000803f0e00000000f304353f00000000f304353f0000000000000000010000000200000000000000c0120000";
    /// 150° to -150° about Y over 2 seconds.
    pub const HEMISPHERE_150: &str = "01000000020000000d00000080ea4677bf00000080ef8384be00000000000000000d00000080ea4677bf00000080ef83843e0000000000000000010000000200000000000000c0120000";
    /// 0, 1 and 3 a second apart: Cubic, Linear and Cubic keys with no
    /// tangent set, the Linear key storing its segment's slope, 2.
    pub const UNSET_TANGENTS: &str = "0200000003000000020000000000000000000000000001000000803f0000004000000040020000004040000000000000000001000000030000000000000060090000c0120000";
}

/// A turn about Y in degrees, in (-180, 180].
fn degrees_about_y(turn: &math::Quat) -> f64 {
    let turn = if turn[0] < 0.0 {
        turn.map(|value| -value)
    } else {
        *turn
    };
    assert!(turn[1].abs() < 1e-6 && turn[3].abs() < 1e-6, "{turn:?}");
    (2.0 * turn[2].atan2(turn[0])).to_degrees()
}

#[test]
fn every_curve_the_animation_editor_saved_reads_and_writes_byte_for_byte() {
    let floats = [
        editor::EMPTY,
        editor::WAIST_X,
        editor::WAIST_Y,
        editor::JAW,
        editor::WAIST_X_Q,
        editor::WAIST_Y_Q,
        editor::UNSET_TANGENTS,
    ]
    .into_iter()
    .chain(editor::WAIST_EULER)
    .chain(editor::CHEST_EULER)
    .chain(editor::NECK_EULER);
    for hex in floats {
        let data = bytes(hex);
        assert_eq!(write_float(&read_float(&data).unwrap()), data, "{hex}");
    }
    for hex in [
        editor::ARM_TURN,
        editor::NECK_TURN,
        editor::CHEST_TURN,
        editor::WAIST_TURN,
        editor::SLERP_200,
        editor::CUBIC_R1,
        editor::HEMISPHERE_150,
    ] {
        let data = bytes(hex);
        assert_eq!(
            write_rotation(&read_rotation(&data).unwrap()),
            data,
            "{hex}"
        );
    }
    assert!(read_float(&bytes(editor::EMPTY)).unwrap().keys.is_empty());
}

#[test]
fn a_rotation_key_s_byte_is_its_interpolation_and_its_tangent_flags() {
    let of = |hex: &str| read_rotation(&bytes(hex)).unwrap().keys;
    let arm = of(editor::ARM_TURN);
    assert_eq!(
        (arm[0].byte, arm[0].interpolation()),
        (0x02, Interpolation::Cubic)
    );
    let chest = of(editor::CHEST_TURN);
    assert_eq!(
        chest
            .iter()
            .map(|key| (key.byte, key.interpolation()))
            .collect::<Vec<_>>(),
        [
            (0x09, Interpolation::Linear),
            (0x0a, Interpolation::Cubic),
            (0x0d, Interpolation::Linear),
        ]
    );
    // GetKeys reads the last key's left tangent as 6, set.
    assert_eq!((chest[2].left, chest[2].right), (6.0, 0.0));
    assert!(of(editor::NECK_TURN).iter().all(|key| key.byte == 0x09));
    // As Luau's `RotationCurveKey.new` writes them: both tangents set.
    for (key, byte) in of(ROTATION).iter().zip([0x0d, 0x0e]) {
        assert_eq!(key.byte, byte);
    }
}

#[test]
fn a_rotation_curve_plays_as_studio_played_its_probes() {
    let probe = |hex: &str| read_rotation(&bytes(hex)).unwrap();
    // The shorter way round: identity to 200° is -80° half way.
    let slerp = probe(editor::SLERP_200);
    assert!((degrees_about_y(&slerp.sample(1.0).unwrap()) + 80.0).abs() < 1e-4);
    // 150° to -150° goes through 180°.
    let hemisphere = probe(editor::HEMISPHERE_150);
    assert!((degrees_about_y(&hemisphere.sample(1.0).unwrap()).abs() - 180.0).abs() < 1e-4);
    // Tangents a second, times the segment's 2 seconds on the slerp's
    // fraction: a right tangent of 1 is 67.5° of 90° half way.
    let cubic = probe(editor::CUBIC_R1);
    assert!((degrees_about_y(&cubic.sample(1.0).unwrap()) - 67.5).abs() < 1e-4);
    // The next key's left tangent of 3, the right 0: -22.5°.
    let mut left = cubic.clone();
    left.keys[0].right = 0.0;
    left.keys[1].left = 3.0;
    assert!((degrees_about_y(&left.sample(1.0).unwrap()) + 22.5).abs() < 1e-4);
    // A tangent stored but not set plays as 0: the right tangent of 1 with
    // its flag cleared is the slerp eased with no tangents, 45° half way.
    let mut unset = cubic.clone();
    unset.keys[0].byte &= !curves::ROTATION_RIGHT_SET;
    assert_eq!(unset.keys[0].interpolation(), Interpolation::Cubic);
    assert!((degrees_about_y(&unset.sample(1.0).unwrap()) - 45.0).abs() < 1e-4);
}

#[test]
fn a_float_curve_plays_its_tangents_by_their_flags_not_their_bytes() {
    let probe = read_float(&bytes(editor::UNSET_TANGENTS)).unwrap();
    // The Linear key stores 2, its segment's slope, in both tangents, not
    // set: the Cubic segment into it plays with 0 there, 0.5 half way, not
    // the 0.25 a left tangent of 2 would give.
    assert_eq!(probe.keys[1].flags, 0);
    assert_eq!((probe.keys[1].left, probe.keys[1].right), (2.0, 2.0));
    assert!((probe.sample(0.5).unwrap() - 0.5).abs() < 1e-12);
    assert!((probe.sample(1.5).unwrap() - 2.0).abs() < 1e-12);
    // Studio's own: a Cubic key of 0, right tangent 2, to a Cubic key of 0
    // two seconds on is 0.5625 at 0.5 seconds and 0.5 at 1.
    let measured = FloatCurve {
        keys: vec![
            FloatKey {
                time: 0,
                interpolation: Interpolation::Cubic,
                flags: RIGHT_SET,
                value: 0.0,
                left: 2.0,
                right: 2.0,
            },
            FloatKey {
                time: 4800,
                interpolation: Interpolation::Cubic,
                flags: 0,
                value: 0.0,
                left: 0.0,
                right: 0.0,
            },
        ],
    };
    assert!((measured.sample(0.5).unwrap() - 0.5625).abs() < 1e-12);
    assert!((measured.sample(1.0).unwrap() - 0.5).abs() < 1e-12);
    // Every curve the editor saved plays the same with the tangents not set
    // stored 0: the mirrors and slopes there aren't played.
    for hex in [editor::WAIST_Y, editor::JAW, editor::NECK_EULER[0]]
        .into_iter()
        .chain(editor::WAIST_EULER)
        .chain(editor::CHEST_EULER)
    {
        let curve = read_float(&bytes(hex)).unwrap();
        assert!(curve.keys.iter().any(|key| {
            (key.flags & LEFT_SET == 0 && key.left != 0.0)
                || (key.flags & RIGHT_SET == 0 && key.right != 0.0)
        }));
        let mut zeroed = curve.clone();
        for key in &mut zeroed.keys {
            if key.flags & LEFT_SET == 0 {
                key.left = 0.0;
            }
            if key.flags & RIGHT_SET == 0 {
                key.right = 0.0;
            }
        }
        for step in 0..=40 {
            let seconds = f64::from(step) / 40.0;
            assert_eq!(
                curve.sample(seconds),
                zeroed.sample(seconds),
                "{hex} {seconds}"
            );
        }
    }
    // The mirror: the dragged key's left, not set, stores its right.
    let waist = read_float(&bytes(editor::WAIST_Y)).unwrap();
    assert_eq!(waist.keys[1].flags, RIGHT_SET);
    assert_eq!(waist.keys[1].left, waist.keys[1].right);
    assert_eq!(waist.keys[2].flags, LEFT_SET);
    assert_eq!((waist.keys[2].left, waist.keys[2].right), (-3.0, -3.0));
}

#[test]
fn a_fitted_float_curve_stores_the_tangents_it_doesn_t_set_as_studio_does() {
    // A Linear segment, then a Cubic one: the Cubic key's left, not set,
    // mirrors its right; the last key's right, not set, mirrors its left.
    let values: Vec<f64> = (0..=40)
        .map(|frame| {
            let seconds = f64::from(frame) / 40.0;
            if seconds <= 0.5 {
                seconds
            } else {
                0.5 + (seconds - 0.5) * 2.0 - (seconds - 0.5).powi(3) * 6.0
            }
        })
        .collect();
    let curve = fit_float(&values, 40.0, 0.00001);
    for key in &curve.keys {
        match key.flags {
            0 => assert_eq!(key.interpolation, Interpolation::Linear),
            LEFT_SET | RIGHT_SET => assert_eq!(key.left, key.right, "{key:?}"),
            _ => {}
        }
    }
    assert!(
        curve
            .keys
            .iter()
            .any(|key| key.flags == RIGHT_SET && key.interpolation == Interpolation::Cubic),
        "{:?}",
        curve.keys
    );
}

#[test]
fn euler_angles_of_every_order_come_back_and_keep_their_reference_at_gimbal_lock() {
    let sets = [
        [0.3, -0.7, 1.1],
        [2.9, 0.2, -2.5],
        [-1.2, 1.4, 0.4],
        [0.0, 0.0, 0.0],
        [0.4, std::f64::consts::FRAC_PI_2, 0.9],
    ];
    for order in 0..6 {
        let axes = order_axes(order).unwrap();
        for angles in sets {
            let turn = euler_turn(axes, &angles);
            let back = euler_angles(&turn, axes, &angles);
            let again = euler_turn(axes, &back);
            let apart =
                math::angle_between(&math::quat_from_mat(&turn), &math::quat_from_mat(&again));
            assert!(apart < 1e-9, "order {order} {angles:?}: {back:?}");
            let middle = axes[1];
            if (angles[middle].abs() - std::f64::consts::FRAC_PI_2).abs() > 1e-6 {
                for axis in 0..3 {
                    assert!(
                        (back[axis] - angles[axis]).abs() < 1e-9,
                        "order {order} {angles:?}: {back:?}"
                    );
                }
            } else {
                // At the lock the outer angle is the reference's.
                assert!((back[axes[0]] - angles[axes[0]]).abs() < 1e-9, "{back:?}");
            }
        }
    }
    // A whole turn on, an angle is solved a whole turn on.
    let axes = order_axes(0).unwrap();
    let back = euler_angles(&euler_turn(axes, &[0.3, 0.2, 0.1]), axes, &[6.5, 0.0, 0.0]);
    assert!(
        (back[0] - (0.3 + std::f64::consts::TAU)).abs() < 1e-9,
        "{back:?}"
    );
    // XYZ is CFrame.Angles: Rx * Ry * Rz.
    let turn = euler_turn(axes, &[0.0, 0.0, std::f64::consts::FRAC_PI_2]);
    assert!((math::mul_vec(&turn, &[1.0, 0.0, 0.0])[1] - 1.0).abs() < 1e-12);
}

#[test]
fn a_fitted_float_curve_plays_its_frames_within_its_tolerance() {
    let fps = 60.0;
    let values: Vec<f64> = (0..=120)
        .map(|frame| {
            let time = f64::from(frame) / fps;
            if time < 0.5 {
                0.25
            } else if time < 1.0 {
                (time * 7.0).sin() * 0.8
            } else {
                0.8 * (7.0f64).sin() + (time - 1.0) * 0.5
            }
        })
        .collect();
    let tolerance = 0.00001;
    let curve = fit_float(&values, fps, tolerance);
    assert!(curve.keys.len() < values.len() / 2, "{}", curve.keys.len());
    assert!(
        curve
            .keys
            .iter()
            .any(|key| key.interpolation == Interpolation::Cubic && key.flags & RIGHT_SET != 0)
    );
    for (frame, value) in values.iter().enumerate() {
        let played = curve.sample(frame as f64 / fps).unwrap();
        assert!(
            (played - value).abs() <= tolerance + 1e-6 * value.abs().max(1.0),
            "{frame}: {played} {value}"
        );
    }
    let data = write_float(&curve);
    assert_eq!(read_float(&data).unwrap(), curve);
    assert!(curve.keys.iter().all(|key| key.time % 40 == 0));
}

#[test]
fn a_fitted_rotation_curve_plays_its_frames_within_its_tolerance() {
    let fps = 60.0;
    // A turn about X, then on about Y, then held, at a frame's spacing.
    let axes = order_axes(0).unwrap();
    let corners = [[0.0, 0.0, 0.0], [0.9, 0.0, 0.0], [0.9, -0.6, 0.2]]
        .map(|angles| math::quat_from_mat(&euler_turn(axes, &angles)));
    let turns: Vec<math::Quat> = (0..=90)
        .map(|frame| match frame {
            0..=30 => curves::slerp(&corners[0], &corners[1], f64::from(frame) / 30.0),
            31..=60 => curves::slerp(&corners[1], &corners[2], f64::from(frame - 30) / 30.0),
            _ => corners[2],
        })
        .collect();
    let curve = fit_rotation(&turns, fps, 0.000025);
    assert!(curve.keys.len() <= 5, "{}", curve.keys.len());
    // Linear, no tangent set.
    assert!(curve.keys.iter().all(|key| key.byte == 0x01));
    for (frame, turn) in turns.iter().enumerate() {
        let played = curve.sample(frame as f64 / fps).unwrap();
        assert!(
            math::angle_between(&played, turn) < 0.00003,
            "{frame}: {}",
            math::angle_between(&played, turn)
        );
    }
    assert_eq!(read_rotation(&write_rotation(&curve)).unwrap(), curve);
}

/// The model of `RBX_FBX_CURVES`, `TestCurves.rbxm`.
fn test_curves() -> rbx_dom_weak::WeakDom {
    let path = std::env::var("RBX_FBX_CURVES")
        .expect("RBX_FBX_CURVES names TestCurves.rbxm, the curves we saved in Studio");
    model::read(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
#[ignore = "needs RBX_FBX_CURVES, TestCurves.rbxm, the curves we saved in Studio"]
fn every_curve_studio_saved_reads_and_writes_byte_for_byte() {
    let dom = test_curves();
    let mut read = 0;
    for instance in dom.descendants() {
        let Some(rbx_dom_weak::types::Variant::BinaryString(data)) =
            instance.properties.get(&"ValuesAndTimes".into())
        else {
            continue;
        };
        let data: &[u8] = data.as_ref();
        let written = match instance.class.as_str() {
            "FloatCurve" => write_float(&read_float(data).unwrap()),
            "RotationCurve" => write_rotation(&read_rotation(data).unwrap()),
            _ => continue,
        };
        assert_eq!(written, data, "{}", instance.name);
        read += 1;
    }
    assert_eq!(read, 6);
}

#[test]
fn a_fitted_rotation_curve_keeps_each_key_on_the_side_of_the_one_before() {
    // A turn and a half about Y over 70 frames at 60 a second: five keys,
    // each segment a little under half a turn, so that keys stored each on
    // its own side would put two on opposite sides.
    let turns: Vec<math::Quat> = (0..=70)
        .map(|frame| {
            let angle = f64::from(frame) / 70.0 * 3.0 * std::f64::consts::PI;
            // As a take gives them: from its matrices, each on whichever
            // side `quat_from_mat` puts it.
            math::quat_from_mat(&math::mat_from_quat(&[
                (angle / 2.0).cos(),
                0.0,
                (angle / 2.0).sin(),
                0.0,
            ]))
        })
        .collect();
    let curve = curves::fit_rotation(&turns, 60.0, 0.0001);
    assert_eq!(curve.keys.len(), 5);
    for pair in curve.keys.windows(2) {
        assert!(math::dot(&pair[0].quat(), &pair[1].quat()) > 0.0);
    }
    for (frame, turn) in turns.iter().enumerate() {
        let played = curve.sample(frame as f64 / 60.0).unwrap();
        assert!(math::angle_between(&played, turn) < 0.0001, "{frame}");
    }
    let bytes = curves::write_rotation(&curve);
    assert_eq!(curves::read_rotation(&bytes).unwrap(), curve);
}
