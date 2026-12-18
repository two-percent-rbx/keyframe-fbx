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
    for byte in [0x0f, 0x1d, 0x01, 0x8d] {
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
    assert!(curve.keys.iter().all(|key| key.byte == 0x0d));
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
