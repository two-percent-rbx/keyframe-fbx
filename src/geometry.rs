//! Reads an FBX `Geometry` into triangles: its polygons, cut into triangles,
//! with each corner's position, normal, UV and colour.

use super::{
    math::{self, Vec3},
    reader::{Node, Property},
};
use anyhow::{Context, bail};

/// One corner of a triangle, in the mesh's own space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// Its point, by its place in `Vertices`, as a skin's clusters name it.
    pub vertex: usize,
    pub position: Vec3,
    pub normal: Option<Vec3>,
    pub uv: Option<[f64; 2]>,
    pub colour: Option<[f64; 4]>,
}

/// The triangles of a mesh, each counter-clockwise seen from where its
/// polygon faces, as the polygon was.
pub struct Geometry {
    pub triangles: Vec<[Corner; 3]>,
}

fn f64_array<'a>(node: &'a Node, name: &str) -> anyhow::Result<std::borrow::Cow<'a, [f64]>> {
    match node.child(name).and_then(|child| child.props.first()) {
        Some(Property::F64Array(values)) => Ok(values.as_slice().into()),
        Some(Property::F32Array(values)) => {
            Ok(values.iter().map(|&value| f64::from(value)).collect())
        }
        _ => bail!("{name} is missing or not an array of numbers"),
    }
}

fn i32_array<'a>(node: &'a Node, name: &str) -> anyhow::Result<&'a [i32]> {
    match node.child(name).and_then(|child| child.props.first()) {
        Some(Property::I32Array(values)) => Ok(values),
        _ => bail!("{name} is missing or not an array of integers"),
    }
}

fn text<'a>(node: &'a Node, name: &str) -> &'a [u8] {
    node.child(name)
        .and_then(|child| child.props.first())
        .and_then(Property::as_bytes)
        .unwrap_or_default()
}

/// A layer element's value at each polygon corner: `width` numbers from the
/// array `values`, mapped as `MappingInformationType` and
/// `ReferenceInformationType` say.
fn layer(
    element: &Node,
    values: &str,
    indices: &str,
    width: usize,
    corners: &Corners,
) -> anyhow::Result<Vec<Vec<f64>>> {
    let data = f64_array(element, values)?;
    if data.len() % width != 0 {
        bail!("{values} is not a whole number of values of {width}");
    }
    let count = data.len() / width;
    let indexed = match text(element, "ReferenceInformationType") {
        b"Direct" => None,
        b"IndexToDirect" | b"Index" => Some(i32_array(element, indices)?),
        other => bail!(
            "{values}'s ReferenceInformationType {:?} is not read",
            String::from_utf8_lossy(other)
        ),
    };
    let mapping = text(element, "MappingInformationType");
    let slot = |corner: usize, polygon: usize, vertex: usize| -> anyhow::Result<usize> {
        let at = match mapping {
            b"ByPolygonVertex" => corner,
            b"ByVertice" | b"ByVertex" | b"ByControlPoint" => vertex,
            b"ByPolygon" => polygon,
            b"AllSame" => 0,
            other => bail!(
                "{values}'s MappingInformationType {:?} is not read",
                String::from_utf8_lossy(other)
            ),
        };
        let index = match indexed {
            Some(indices) => {
                let index = *indices
                    .get(at)
                    .with_context(|| format!("{values}'s index runs short"))?;
                usize::try_from(index).context("A layer index is negative")?
            }
            None => at,
        };
        if index >= count {
            bail!("{values} has no value {index}");
        }
        Ok(index)
    };
    (0..corners.vertices.len())
        .map(|corner| {
            let index = slot(corner, corners.polygon_of[corner], corners.vertices[corner])?;
            Ok(data[index * width..(index + 1) * width].to_vec())
        })
        .collect()
}

/// The polygon corners: each one's control point and polygon.
struct Corners {
    vertices: Vec<usize>,
    polygon_of: Vec<usize>,
    /// Each polygon's first corner, and one past its last at the end.
    starts: Vec<usize>,
}

fn read_corners(indices: &[i32], vertex_count: usize) -> anyhow::Result<Corners> {
    let mut corners = Corners {
        vertices: Vec::with_capacity(indices.len()),
        polygon_of: Vec::with_capacity(indices.len()),
        starts: vec![0],
    };
    for &index in indices {
        // A polygon's last corner is stored as its bitwise not.
        let (vertex, is_last) = if index < 0 {
            (!index, true)
        } else {
            (index, false)
        };
        let vertex = usize::try_from(vertex).unwrap();
        if vertex >= vertex_count {
            bail!("A polygon uses vertex {vertex} of {vertex_count}");
        }
        corners.vertices.push(vertex);
        corners.polygon_of.push(corners.starts.len() - 1);
        if is_last {
            corners.starts.push(corners.vertices.len());
        }
    }
    if *corners.starts.last().unwrap() != corners.vertices.len() {
        bail!("PolygonVertexIndex's last polygon has no end");
    }
    Ok(corners)
}

pub fn read(node: &Node) -> anyhow::Result<Geometry> {
    let positions = f64_array(node, "Vertices")?;
    if positions.len() % 3 != 0 {
        bail!("Vertices is not a whole number of points");
    }
    if !positions.iter().all(|value| value.is_finite()) {
        bail!("A vertex is not finite");
    }
    let positions: Vec<Vec3> = positions.as_chunks::<3>().0.to_vec();
    let corners = read_corners(i32_array(node, "PolygonVertexIndex")?, positions.len())?;

    let normals = node
        .child("LayerElementNormal")
        .map(|element| layer(element, "Normals", "NormalsIndex", 3, &corners))
        .transpose()
        .context("Failed to read the normals")?;
    let uvs = node
        .child("LayerElementUV")
        .map(|element| layer(element, "UV", "UVIndex", 2, &corners))
        .transpose()
        .context("Failed to read the UVs")?;
    let colours = node
        .child("LayerElementColor")
        .map(|element| layer(element, "Colors", "ColorIndex", 4, &corners))
        .transpose()
        .context("Failed to read the vertex colours")?;

    let corner = |index: usize| Corner {
        vertex: corners.vertices[index],
        position: positions[corners.vertices[index]],
        normal: normals
            .as_ref()
            .map(|normals| [normals[index][0], normals[index][1], normals[index][2]])
            .filter(|normal| normal.iter().all(|value| value.is_finite())),
        uv: uvs
            .as_ref()
            .map(|uvs| [uvs[index][0], uvs[index][1]])
            .filter(|uv| uv.iter().all(|value| value.is_finite())),
        colour: colours
            .as_ref()
            .map(|colours| {
                let colour = &colours[index];
                [colour[0], colour[1], colour[2], colour[3]]
            })
            .filter(|colour| colour.iter().all(|value| value.is_finite())),
    };

    let mut triangles = Vec::new();
    for polygon in corners.starts.windows(2) {
        let polygon: Vec<usize> = (polygon[0]..polygon[1]).collect();
        let points: Vec<Vec3> = polygon
            .iter()
            .map(|&index| positions[corners.vertices[index]])
            .collect();
        for [a, b, c] in triangulate(&points) {
            triangles.push([corner(polygon[a]), corner(polygon[b]), corner(polygon[c])]);
        }
    }
    Ok(Geometry { triangles })
}

/// The polygon's normal by Newell's method, which holds for a polygon that
/// isn't flat or convex.
fn polygon_normal(points: &[Vec3]) -> Vec3 {
    let mut normal = [0.0; 3];
    for (index, a) in points.iter().enumerate() {
        let b = &points[(index + 1) % points.len()];
        normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
        normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
        normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    normal
}

/// Cuts a polygon into triangles that keep its winding, by clipping ears, so
/// that a polygon that isn't convex is cut inside itself. A polygon that
/// can't be clipped, such as one that crosses itself, is cut as a fan. A
/// polygon of fewer than three corners gives none.
pub fn triangulate(points: &[Vec3]) -> Vec<[usize; 3]> {
    let count = points.len();
    if count < 3 {
        return Vec::new();
    }
    if count == 3 {
        return vec![[0, 1, 2]];
    }
    let fan = || (1..count - 1).map(|index| [0, index, index + 1]).collect();
    let Some(normal) = math::normalize3(&polygon_normal(points)) else {
        return fan();
    };

    let turn = |a: usize, b: usize, c: usize| {
        let ab = math::sub(&points[b], &points[a]);
        let bc = math::sub(&points[c], &points[b]);
        math::dot3(&math::cross(&ab, &bc), &normal)
    };
    let inside = |point: usize, triangle: [usize; 3]| {
        let [a, b, c] = triangle;
        let edge = |from: usize, to: usize| {
            let along = math::sub(&points[to], &points[from]);
            let towards = math::sub(&points[point], &points[from]);
            math::dot3(&math::cross(&along, &towards), &normal)
        };
        edge(a, b) >= 0.0 && edge(b, c) >= 0.0 && edge(c, a) >= 0.0
    };

    let mut left: Vec<usize> = (0..count).collect();
    let mut triangles = Vec::with_capacity(count - 2);
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&at| {
            let triangle = [left[(at + n - 1) % n], left[at], left[(at + 1) % n]];
            turn(triangle[0], triangle[1], triangle[2]) > 0.0
                && left
                    .iter()
                    .filter(|point| !triangle.contains(point))
                    .all(|&point| !inside(point, triangle))
        });
        let Some(at) = ear else {
            return fan();
        };
        triangles.push([left[(at + n - 1) % n], left[at], left[(at + 1) % n]]);
        left.remove(at);
    }
    triangles.push([left[0], left[1], left[2]]);
    triangles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(points: &[Vec3], triangles: &[[usize; 3]]) -> f64 {
        triangles
            .iter()
            .map(|&[a, b, c]| {
                let ab = math::sub(&points[b], &points[a]);
                let ac = math::sub(&points[c], &points[a]);
                math::cross(&ab, &ac)[2] / 2.0
            })
            .sum()
    }

    #[test]
    fn a_square_is_two_triangles_that_keep_its_winding() {
        let square = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let triangles = triangulate(&square);
        assert_eq!(triangles.len(), 2);
        assert!((area(&square, &triangles) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_concave_polygon_is_cut_inside_itself() {
        // An L of three unit squares, its notch at (1, 1).
        let l = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        let triangles = triangulate(&l);
        assert_eq!(triangles.len(), 4);
        // Every triangle turns the polygon's way, so none lies outside it
        // and the areas add up.
        for &[a, b, c] in &triangles {
            assert!(area(&l, &[[a, b, c]]) > 0.0, "{triangles:?}");
        }
        assert!((area(&l, &triangles) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn corners_end_at_a_negative_index() {
        let corners = read_corners(&[0, 1, -3, 2, 1, 3, -1], 4).unwrap();
        assert_eq!(corners.vertices, [0, 1, 2, 2, 1, 3, 0]);
        assert_eq!(corners.starts, [0, 3, 7]);
        assert!(read_corners(&[0, 1, 2], 3).is_err());
        assert!(read_corners(&[0, 1, -5], 3).is_err());
    }
}
