//! Meshes put together from simple solids, coloured per vertex, so a whole
//! grandstand or a copse of trees is one mesh and one draw.

use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

#[derive(Default, Clone)]
pub struct Shape {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub uvs: Vec<[f32; 2]>,
    /// Only for meshes with a normal map: one per vertex, or none at all.
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// What may shine by night: not part of the mesh.
    pub panes: Vec<Pane>,
}

/// A window, or a lamp of some colour.
#[derive(Clone)]
pub struct Pane {
    pub at: Transform,
    pub size: Vec3,
    pub lamp: Option<Vec3>,
}

/// A colour as painted, from sRGB, to the linear values meshes carry.
pub fn srgb(r: f32, g: f32, b: f32) -> Vec3 {
    let c = Color::srgb(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

impl Shape {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn vertex(&mut self, position: Vec3, normal: Vec3, color: Vec3, uv: Vec2) -> u32 {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.colors.push([color.x, color.y, color.z, 1.0]);
        self.uvs.push(uv.to_array());
        self.positions.len() as u32 - 1
    }

    /// A flat four-sided face, corners counterclockwise as seen.
    pub fn quad(&mut self, corners: [Vec3; 4], color: Vec3) {
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
        let uvs = [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::ZERO];
        let i = self.positions.len() as u32;
        for (c, uv) in corners.into_iter().zip(uvs) {
            self.vertex(c, normal, color, uv);
        }
        self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    /// A box of full `size` around `at`.
    pub fn cuboid(&mut self, at: Transform, size: Vec3, color: Vec3) {
        let h = size / 2.0;
        let p = |x: f32, y: f32, z: f32| at.transform_point(Vec3::new(x * h.x, y * h.y, z * h.z));
        for face in [
            [p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)],
            [p(1., -1., -1.), p(-1., -1., -1.), p(-1., 1., -1.), p(1., 1., -1.)],
            [p(1., -1., 1.), p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.)],
            [p(-1., -1., -1.), p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.)],
            [p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.), p(-1., 1., -1.)],
            [p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.)],
        ] {
            self.quad(face, color);
        }
    }

    /// The back of a sign, `deep` behind its middle: bare metal, whatever
    /// colour the front has.
    pub fn back(&mut self, at: Transform, wide: f32, high: f32, deep: f32) {
        let p = |x: f32, y: f32| at.transform_point(Vec3::new(x * wide / 2.0, y * high / 2.0, -deep));
        self.quad([p(1.0, -1.0), p(-1.0, -1.0), p(-1.0, 1.0), p(1.0, 1.0)], srgb(0.56, 0.58, 0.60));
    }

    /// A window: behind it there may be light by night. A little larger than
    /// the glass drawn there.
    pub fn pane(&mut self, at: Transform, size: Vec3) {
        self.panes.push(Pane { at, size: size + 0.04, lamp: None });
    }

    /// A lamp that is on every night.
    pub fn lamp(&mut self, at: Transform, size: Vec3, color: Vec3) {
        self.panes.push(Pane { at, size, lamp: Some(color) });
    }

    /// A round bar or cone standing on `at`'s origin along its y, `foot`
    /// and `top` its radii; capped where it has a radius.
    pub fn round(&mut self, at: Transform, foot: f32, top: f32, height: f32, sides: u32, color: Vec3) {
        let slope = (foot - top) / height.max(1e-4);
        let first = self.positions.len() as u32;
        for k in 0..=sides {
            let a = TAU * k as f32 / sides as f32;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let normal = at.rotation * (out + Vec3::Y * slope).normalize();
            let u = k as f32 / sides as f32;
            self.vertex(at.transform_point(out * foot), normal, color, Vec2::new(u, 1.0));
            self.vertex(at.transform_point(out * top + Vec3::Y * height), normal, color, Vec2::new(u, 0.0));
        }
        for k in 0..sides {
            let i = first + 2 * k;
            self.indices.extend([i, i + 1, i + 2, i + 2, i + 1, i + 3]);
        }
        for (radius, y, up) in [(foot, 0.0, -1.0), (top, height, 1.0)] {
            if radius < 1e-3 {
                continue;
            }
            let normal = at.rotation * Vec3::Y * up;
            let middle = self.vertex(at.transform_point(Vec3::Y * y), normal, color, Vec2::splat(0.5));
            for k in 0..sides {
                let a = TAU * k as f32 / sides as f32;
                self.vertex(at.transform_point(Vec3::new(a.cos() * radius, y, a.sin() * radius)), normal, color, Vec2::splat(0.5));
            }
            for k in 0..sides {
                let (a, b) = (middle + 1 + k, middle + 1 + (k + 1) % sides);
                if up > 0.0 {
                    self.indices.extend([middle, b, a]);
                } else {
                    self.indices.extend([middle, a, b]);
                }
            }
        }
    }

    /// An egg: a ball stretched to these half sizes.
    pub fn egg(&mut self, at: Transform, half: Vec3, color: Vec3) {
        const SIDES: u32 = 14;
        const RINGS: u32 = 9;
        let first = self.positions.len() as u32;
        for r in 0..=RINGS {
            let (y, out) = (std::f32::consts::PI * r as f32 / RINGS as f32).sin_cos();
            for s in 0..=SIDES {
                let (sin, cos) = (TAU * s as f32 / SIDES as f32).sin_cos();
                let p = Vec3::new(cos * y, out, sin * y);
                self.vertex(at.transform_point(p * half), at.rotation * (p / half).normalize_or(Vec3::Y), color, Vec2::ZERO);
            }
        }
        for r in 0..RINGS {
            for s in 0..SIDES {
                let a = first + r * (SIDES + 1) + s;
                let b = a + SIDES + 1;
                self.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
    }

    pub fn mesh(self) -> Mesh {
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices));
        if self.tangents.is_empty() { mesh } else { mesh.with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents) }
    }
}
