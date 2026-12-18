//! A dynamic head's FACS data, as its mesh file holds it (`docs/mapping.md`,
//! The face, As built (slice 11)): the face bones, the FACS controls by
//! their abbreviations, and for each bone and pose its move and its turn,
//! six matrices of a row a bone and a column a pose, the controls' then the
//! correctives'.
//!
//! The layout is the community specification of the mesh format's
//! (`FileMeshFacsData`), checked against every head Roblox served in a
//! Studio cache (125 files, of 5.00 and 7.00): a 5.00 file holds it after
//! its subsets, its size in the header; a `FACS` chunk (version 1) of a 6.00
//! or 7.00 file holds its size and then it. Anything else is refused, and
//! [`write`] gives back the bytes [`read`] read.

use super::math::{self, Mat3, Vec3};
use anyhow::{Context, bail, ensure};

/// Each FACS control's abbreviation, as a mesh file names it, and the
/// property of `FaceControls` it stands for, as the community specification
/// lists them.
pub const CONTROLS: [(&str, &str); 50] = [
    ("c_COR", "Corrugator"),
    ("c_CR", "ChinRaiser"),
    ("c_CRUL", "ChinRaiserUpperLip"),
    ("c_ELD", "EyesLookDown"),
    ("c_ELL", "EyesLookLeft"),
    ("c_ELR", "EyesLookRight"),
    ("c_ELU", "EyesLookUp"),
    ("c_FN", "Funneler"),
    ("c_FP", "FlatPucker"),
    ("c_JD", "JawDrop"),
    ("c_JL", "JawLeft"),
    ("c_JR", "JawRight"),
    ("c_LLS", "LowerLipSuck"),
    ("c_LP", "LipPresser"),
    ("c_LPT", "LipsTogether"),
    ("c_ML", "MouthLeft"),
    ("c_MR", "MouthRight"),
    ("c_PK", "Pucker"),
    ("c_TD", "TongueDown"),
    ("c_TO", "TongueOut"),
    ("c_TU", "TongueUp"),
    ("c_ULS", "UpperLipSuck"),
    ("l_BL", "LeftBrowLowerer"),
    ("l_CHP", "LeftCheekPuff"),
    ("l_CHR", "LeftCheekRaiser"),
    ("l_DM", "LeftDimpler"),
    ("l_EC", "LeftEyeClosed"),
    ("l_EULR", "LeftEyeUpperLidRaiser"),
    ("l_IBR", "LeftInnerBrowRaiser"),
    ("l_LCD", "LeftLipCornerDown"),
    ("l_LCP", "LeftLipCornerPuller"),
    ("l_LLD", "LeftLowerLipDepressor"),
    ("l_LS", "LeftLipStretcher"),
    ("l_NW", "LeftNoseWrinkler"),
    ("l_OBR", "LeftOuterBrowRaiser"),
    ("l_ULR", "LeftUpperLipRaiser"),
    ("r_BL", "RightBrowLowerer"),
    ("r_CHP", "RightCheekPuff"),
    ("r_CHR", "RightCheekRaiser"),
    ("r_DM", "RightDimpler"),
    ("r_EC", "RightEyeClosed"),
    ("r_EULR", "RightEyeUpperLidRaiser"),
    ("r_IBR", "RightInnerBrowRaiser"),
    ("r_LCD", "RightLipCornerDown"),
    ("r_LCP", "RightLipCornerPuller"),
    ("r_LLD", "RightLowerLipDepressor"),
    ("r_LS", "RightLipStretcher"),
    ("r_NW", "RightNoseWrinkler"),
    ("r_OBR", "RightOuterBrowRaiser"),
    ("r_ULR", "RightUpperLipRaiser"),
];

/// The `FaceControls` property an abbreviation stands for.
pub fn control_name(abbreviation: &str) -> Option<&'static str> {
    CONTROLS
        .iter()
        .find(|(short, _)| *short == abbreviation)
        .map(|(_, name)| *name)
}

/// One of the six matrices, a row a bone and a column a pose: its values as
/// floats (version 1), or quantized from `min` to `max` over 0 to 65535
/// (version 2).
#[derive(Debug, Clone, PartialEq)]
pub enum Matrix {
    Raw {
        rows: u32,
        columns: u32,
        values: Vec<f32>,
    },
    Quantized {
        rows: u32,
        columns: u32,
        min: f32,
        max: f32,
        values: Vec<u16>,
    },
}

impl Matrix {
    fn size(&self) -> (u32, u32) {
        match self {
            Matrix::Raw { rows, columns, .. } | Matrix::Quantized { rows, columns, .. } => {
                (*rows, *columns)
            }
        }
    }

    /// The value at a row and a column, as Roblox reads it: a quantized one
    /// `min` plus its step times `(max - min) / 65535`.
    pub fn value(&self, row: usize, column: usize) -> f64 {
        match self {
            Matrix::Raw {
                columns, values, ..
            } => f64::from(values[row * *columns as usize + column]),
            Matrix::Quantized {
                columns,
                min,
                max,
                values,
                ..
            } => {
                let step = values[row * *columns as usize + column];
                dequantized(*min, *max, step)
            }
        }
    }
}

fn dequantized(min: f32, max: f32, step: u16) -> f64 {
    let precision = (max - min) / 65535.0;
    f64::from(min + f32::from(step) * precision)
}

/// A mesh file's FACS data.
#[derive(Debug, Clone, PartialEq)]
pub struct Facs {
    /// The face bones, each a row of the matrices.
    pub bones: Vec<String>,
    /// The controls' abbreviations, each a column of the matrices.
    pub controls: Vec<String>,
    /// The moves along X, Y and Z, in the bone's own axes, and the turns
    /// about them, in degrees, applied after the move, X then Y then Z as
    /// `CFrame.fromEulerAnglesXYZ` turns.
    pub matrices: [Matrix; 6],
    /// The correctives of two controls and of three, by the controls'
    /// places, each a column after the controls'.
    pub twos: Vec<[u16; 2]>,
    pub threes: Vec<[u16; 3]>,
}

/// The FACS data of a mesh file's bytes: a 5.00 file's section after its
/// subsets, or a 6.00 or 7.00 file's `FACS` chunk after its size. `None`
/// where the file has none; an error where it has some that isn't laid out
/// as the specification has it.
pub fn of_file(bytes: &[u8]) -> Option<anyhow::Result<&[u8]>> {
    if bytes.starts_with(b"version 5.00\n") {
        return of_five(bytes);
    }
    if bytes.starts_with(b"version 6.00\n") || bytes.starts_with(b"version 7.00\n") {
        return of_chunks(bytes);
    }
    None
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// A 5.00 file's FACS section: after its 32-byte header, its vertices, their
/// envelopes, its faces, levels, bones, bone names and subsets.
fn of_five(bytes: &[u8]) -> Option<anyhow::Result<&[u8]>> {
    let header = b"version 5.00\n".len();
    let field = |at: usize, width: usize| -> Option<usize> {
        match width {
            2 => u16_at(bytes, header + at).map(usize::from),
            _ => u32_at(bytes, header + at).map(|value| value as usize),
        }
    };
    let size = field(28, 4)?;
    if size == 0 {
        return None;
    }
    let found = || -> anyhow::Result<&[u8]> {
        let read = |at, width| field(at, width).context("The 5.00 mesh's header ends early");
        ensure!(read(0, 2)? == 32, "The 5.00 mesh's header isn't 32 bytes");
        ensure!(
            read(24, 4)? == 1,
            "The 5.00 mesh's FACS data isn't of format 1"
        );
        let vertices = read(4, 4)?;
        let faces = read(8, 4)?;
        let levels = read(12, 2)?;
        let bones = read(14, 2)?;
        let names = read(16, 4)?;
        let subsets = read(20, 2)?;
        let envelopes = if bones > 0 { vertices * 8 } else { 0 };
        let start = header
            + 32
            + vertices * 40
            + envelopes
            + faces * 12
            + levels * 4
            + bones * 60
            + names
            + subsets * 72;
        ensure!(
            start + size == bytes.len(),
            "The 5.00 mesh's FACS data doesn't end the file"
        );
        Ok(&bytes[start..])
    };
    Some(found())
}

/// A 6.00 or 7.00 file's `FACS` chunk's data after its size.
fn of_chunks(bytes: &[u8]) -> Option<anyhow::Result<&[u8]>> {
    let mut at = b"version 7.00\n".len();
    let mut found = None;
    while at + 16 <= bytes.len() {
        let name = &bytes[at..at + 8];
        let version = u32_at(bytes, at + 8)?;
        let size = u32_at(bytes, at + 12)? as usize;
        let data = bytes.get(at + 16..at + 16 + size)?;
        if name == b"FACS\0\0\0\0" {
            found = Some((version, data));
        }
        at += 16 + size;
    }
    let (version, data) = found?;
    let inner = || -> anyhow::Result<&[u8]> {
        ensure!(version == 1, "The mesh's FACS chunk is version {version}");
        let size = u32_at(data, 0).context("The mesh's FACS chunk ends early")? as usize;
        ensure!(
            size + 4 == data.len(),
            "The mesh's FACS chunk holds {} bytes after its size, which says {size}",
            data.len().saturating_sub(4)
        );
        Ok(&data[4..])
    };
    Some(inner())
}

/// A little-endian reader of the data.
struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> anyhow::Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .context("The FACS data ends early")?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u16(&mut self) -> anyhow::Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> anyhow::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> anyhow::Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

/// The names of a blob of names each ended by a `0`: none for an empty one.
fn names(blob: &[u8], what: &str) -> anyhow::Result<Vec<String>> {
    if blob.is_empty() {
        return Ok(Vec::new());
    }
    let Some(body) = blob.strip_suffix(&[0]) else {
        bail!("The FACS data's {what} names don't end in a 0");
    };
    body.split(|&byte| byte == 0)
        .map(|name| {
            ensure!(!name.is_empty(), "The FACS data has an empty {what} name");
            String::from_utf8(name.to_vec())
                .with_context(|| format!("A {what} name of the FACS data isn't UTF-8"))
        })
        .collect()
}

fn read_matrix(reader: &mut Bytes) -> anyhow::Result<Matrix> {
    let version = reader.u16()?;
    let rows = reader.u32()?;
    let columns = reader.u32()?;
    let count = (rows as usize)
        .checked_mul(columns as usize)
        .filter(|&count| count <= reader.bytes.len())
        .context("A FACS matrix is larger than its data")?;
    match version {
        1 => Ok(Matrix::Raw {
            rows,
            columns,
            values: (0..count)
                .map(|_| reader.f32())
                .collect::<anyhow::Result<_>>()?,
        }),
        2 => {
            let min = reader.f32()?;
            let max = reader.f32()?;
            ensure!(
                min.is_finite() && max.is_finite() && min <= max,
                "A quantized FACS matrix runs from {min} to {max}"
            );
            Ok(Matrix::Quantized {
                rows,
                columns,
                min,
                max,
                values: (0..count)
                    .map(|_| reader.u16())
                    .collect::<anyhow::Result<_>>()?,
            })
        }
        other => bail!("A FACS matrix is version {other}, which rbx-fbx doesn't read"),
    }
}

/// The FACS data of its bytes, refusing anything the specification doesn't
/// lay out: its sizes as its parts are, every name ended by a `0`, six
/// matrices of a row a bone and a column a control or corrective, each a
/// version 1 or 2 one, correctives of controls, every byte read.
pub fn read(bytes: &[u8]) -> anyhow::Result<Facs> {
    let mut reader = Bytes { bytes, at: 0 };
    let bone_names = reader.u32()? as usize;
    let control_names = reader.u32()? as usize;
    let transforms = u64::from_le_bytes(reader.take(8)?.try_into().unwrap());
    let twos_size = reader.u32()? as usize;
    let threes_size = reader.u32()? as usize;
    let bones = names(reader.take(bone_names)?, "bone")?;
    let controls = names(reader.take(control_names)?, "control")?;
    let start = reader.at;
    let matrices: Vec<Matrix> = (0..6)
        .map(|_| read_matrix(&mut reader))
        .collect::<anyhow::Result<_>>()?;
    ensure!(
        (reader.at - start) as u64 == transforms,
        "The FACS data's matrices take {} bytes, and its header says {transforms}",
        reader.at - start
    );
    ensure!(
        twos_size.is_multiple_of(4) && threes_size.is_multiple_of(6),
        "The FACS data's correctives aren't whole"
    );
    let twos: Vec<[u16; 2]> = (0..twos_size / 4)
        .map(|_| Ok([reader.u16()?, reader.u16()?]))
        .collect::<anyhow::Result<_>>()?;
    let threes: Vec<[u16; 3]> = (0..threes_size / 6)
        .map(|_| Ok([reader.u16()?, reader.u16()?, reader.u16()?]))
        .collect::<anyhow::Result<_>>()?;
    ensure!(
        reader.at == bytes.len(),
        "The FACS data has {} bytes after its correctives",
        bytes.len() - reader.at
    );
    let mut sorted = bones.clone();
    sorted.sort();
    sorted.dedup();
    ensure!(
        sorted.len() == bones.len(),
        "The FACS data names a bone twice"
    );
    for control in &controls {
        ensure!(
            control_name(control).is_some(),
            "The FACS data's control {control} is none the specification lists"
        );
    }
    let mut sorted = controls.clone();
    sorted.sort();
    sorted.dedup();
    ensure!(
        sorted.len() == controls.len(),
        "The FACS data names a control twice"
    );
    let columns = controls.len() + twos.len() + threes.len();
    for matrix in &matrices {
        let (rows, found) = matrix.size();
        ensure!(
            rows as usize == bones.len() && found as usize == columns,
            "A FACS matrix is {rows} by {found}, not a row for each of {} bones and a column for \
             each of {columns} poses",
            bones.len()
        );
    }
    // Each corrective's set of controls, which no other corrective may have:
    // a pose's look is the poses whose controls it has, so two of one set
    // would each show the other.
    let mut sets: Vec<Vec<u16>> = Vec::new();
    for corrective in twos
        .iter()
        .map(|two| &two[..])
        .chain(threes.iter().map(|three| &three[..]))
    {
        let mut set = corrective.to_vec();
        set.sort_unstable();
        ensure!(
            !sets.contains(&set),
            "Two FACS correctives are of the same controls"
        );
        sets.push(set);
        ensure!(
            corrective
                .iter()
                .all(|&control| usize::from(control) < controls.len()),
            "A FACS corrective names a control the data doesn't have"
        );
        let mut sorted = corrective.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        ensure!(
            sorted.len() == corrective.len(),
            "A FACS corrective names a control twice"
        );
    }
    let matrices: [Matrix; 6] = matrices.try_into().unwrap();
    Ok(Facs {
        bones,
        controls,
        matrices,
        twos,
        threes,
    })
}

fn name_blob(names: &[String]) -> Vec<u8> {
    let mut blob = Vec::new();
    for name in names {
        blob.extend_from_slice(name.as_bytes());
        blob.push(0);
    }
    blob
}

fn write_matrix(bytes: &mut Vec<u8>, matrix: &Matrix) {
    match matrix {
        Matrix::Raw {
            rows,
            columns,
            values,
        } => {
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&rows.to_le_bytes());
            bytes.extend_from_slice(&columns.to_le_bytes());
            for value in values {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        Matrix::Quantized {
            rows,
            columns,
            min,
            max,
            values,
        } => {
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&rows.to_le_bytes());
            bytes.extend_from_slice(&columns.to_le_bytes());
            bytes.extend_from_slice(&min.to_le_bytes());
            bytes.extend_from_slice(&max.to_le_bytes());
            for value in values {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
}

/// The bytes of FACS data, as a 5.00 file's section or a `FACS` chunk's
/// after its size holds them.
pub fn write(facs: &Facs) -> Vec<u8> {
    let bones = name_blob(&facs.bones);
    let controls = name_blob(&facs.controls);
    let mut transforms = Vec::new();
    for matrix in &facs.matrices {
        write_matrix(&mut transforms, matrix);
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(bones.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(controls.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(transforms.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&((facs.twos.len() * 4) as u32).to_le_bytes());
    bytes.extend_from_slice(&((facs.threes.len() * 6) as u32).to_le_bytes());
    bytes.extend(bones);
    bytes.extend(controls);
    bytes.extend(transforms);
    for two in &facs.twos {
        for control in two {
            bytes.extend_from_slice(&control.to_le_bytes());
        }
    }
    for three in &facs.threes {
        for control in three {
            bytes.extend_from_slice(&control.to_le_bytes());
        }
    }
    bytes
}

/// A skinned 4.00 file, as `mesh::write_skinned` writes one, as a 5.00 file
/// with the FACS data `facs`: its header 32 bytes, FACS format 1 and the
/// data's size after the 4.00 header's, and the data after its subsets.
pub fn with_facs(four: &[u8], facs: &[u8]) -> Vec<u8> {
    let line = b"version 4.00\n".len();
    debug_assert!(four.starts_with(b"version 4.00\n"));
    let mut bytes = b"version 5.00\n".to_vec();
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&four[line + 2..line + 24]);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(facs.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&four[line + 24..]);
    bytes.extend_from_slice(facs);
    bytes
}

impl Facs {
    /// How many poses the data has: its controls', then its correctives'.
    pub fn pose_count(&self) -> usize {
        self.controls.len() + self.twos.len() + self.threes.len()
    }

    /// The controls a pose combines, by their places: one for a control's.
    pub fn parts(&self, pose: usize) -> Vec<usize> {
        let controls = self.controls.len();
        if pose < controls {
            return vec![pose];
        }
        let pose = pose - controls;
        match self.twos.get(pose) {
            Some(two) => two.iter().map(|&at| usize::from(at)).collect(),
            None => self.threes[pose - self.twos.len()]
                .iter()
                .map(|&at| usize::from(at))
                .collect(),
        }
    }

    /// A pose's name as Roblox's importer reads a frame's: its control's
    /// property, or a corrective's controls' joined by `_`.
    pub fn pose_name(&self, pose: usize) -> String {
        self.parts(pose)
            .iter()
            .map(|&control| control_name(&self.controls[control]).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("_")
    }

    /// The poses a pose's frame shows together: itself, and for a
    /// corrective each control it combines and each corrective of some of
    /// them, as Roblox adds every pose whose controls are all on.
    pub fn shown(&self, pose: usize) -> Vec<usize> {
        let parts = self.parts(pose);
        if parts.len() == 1 {
            return vec![pose];
        }
        (0..self.pose_count())
            .filter(|&other| self.parts(other).iter().all(|part| parts.contains(part)))
            .collect()
    }

    /// A bone's move and turn of one pose alone, as the data holds them.
    pub fn own(&self, bone: usize, pose: usize) -> [Vec3; 2] {
        let value = |at: usize| self.matrices[at].value(bone, pose);
        [
            [value(0), value(1), value(2)],
            [value(3), value(4), value(5)],
        ]
    }

    /// A bone's move and turn at a pose's frame: the sum of those of the
    /// poses it shows (see `shown`), as Roblox adds them.
    pub fn shown_at(&self, bone: usize, pose: usize) -> [Vec3; 2] {
        self.shown(pose)
            .into_iter()
            .fold([[0.0; 3]; 2], |sum, shown| {
                let own = self.own(bone, shown);
                [math::add(&sum[0], &own[0]), math::add(&sum[1], &own[1])]
            })
    }

    /// The data with each value of `set` (by matrix, bone and pose) in place
    /// of its own. A quantized matrix keeps its range and every value not
    /// set; one where a set value is outside its range becomes a raw one of
    /// its values as Roblox reads them, so that none is moved.
    pub fn with_values(&self, set: &[(usize, usize, usize, f64)]) -> Facs {
        let mut facs = self.clone();
        for (at, matrix) in facs.matrices.iter_mut().enumerate() {
            let changes: Vec<(usize, f64)> = set
                .iter()
                .filter(|(found, ..)| *found == at)
                .map(|&(_, bone, pose, value)| (bone, pose, value))
                .map(|(bone, pose, value)| {
                    let (_, columns) = matrix.size();
                    (bone * columns as usize + pose, value)
                })
                .collect();
            if changes.is_empty() {
                continue;
            }
            if let Matrix::Quantized {
                min, max, values, ..
            } = matrix
            {
                let fits = changes
                    .iter()
                    .all(|&(_, value)| value >= f64::from(*min) && value <= f64::from(*max));
                if fits && *max > *min {
                    let span = f64::from(*max) - f64::from(*min);
                    for &(at, value) in &changes {
                        let step = ((value - f64::from(*min)) / span * 65535.0)
                            .round()
                            .clamp(0.0, 65535.0) as u16;
                        values[at] = step;
                    }
                    continue;
                }
            }
            let (rows, columns) = matrix.size();
            let mut values: Vec<f32> = (0..rows as usize)
                .flat_map(|row| (0..columns as usize).map(move |column| (row, column)))
                .map(|(row, column)| matrix.value(row, column) as f32)
                .collect();
            for &(at, value) in &changes {
                values[at] = value as f32;
            }
            *matrix = Matrix::Raw {
                rows,
                columns,
                values,
            };
        }
        facs
    }
}

/// The turn of Euler angles in degrees as `CFrame.fromEulerAnglesXYZ` makes
/// it: about Z, then Y, then X, `Rx * Ry * Rz`.
pub fn turn(degrees: &Vec3) -> Mat3 {
    math::mul(
        &math::axis_rotation(0, degrees[0]),
        &math::mul(
            &math::axis_rotation(1, degrees[1]),
            &math::axis_rotation(2, degrees[2]),
        ),
    )
}

/// The Euler angles in degrees `turn` makes a rotation of, each within a
/// whole turn of `near`'s and the two solutions' nearer to it.
pub fn angles(rotation: &Mat3, near: &Vec3) -> Vec3 {
    let m = rotation;
    let cy = m[0][0].hypot(m[0][1]);
    let solutions: Vec<Vec3> = if cy > 16.0 * f64::from(f32::EPSILON) {
        let x = (-m[1][2]).atan2(m[2][2]);
        let y = m[0][2].atan2(cy);
        let z = (-m[0][1]).atan2(m[0][0]);
        vec![
            [x, y, z],
            [
                x + std::f64::consts::PI,
                std::f64::consts::PI - y,
                z + std::f64::consts::PI,
            ],
        ]
    } else {
        vec![[m[2][1].atan2(m[1][1]), m[0][2].atan2(cy), 0.0]]
    };
    let wrapped = |angles: Vec3| -> Vec3 {
        [0, 1, 2].map(|axis| {
            let degrees = angles[axis].to_degrees();
            degrees + ((near[axis] - degrees) / 360.0).round() * 360.0
        })
    };
    let apart = |angles: &Vec3| -> f64 {
        (0..3)
            .map(|axis| (angles[axis] - near[axis]).abs())
            .fold(0.0, f64::max)
    };
    solutions
        .into_iter()
        .map(wrapped)
        .min_by(|a, b| apart(a).total_cmp(&apart(b)))
        .unwrap()
}
