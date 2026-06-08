// This file contains utility functions for the Vis3D-Web library.
use crate::{model, texture};
use anyhow::*;
use gltf::Gltf;
use stl_io::*;
use wgpu::util::DeviceExt;

#[allow(dead_code)]
pub fn open_stl_file(file_bytes: Vec<u8>) -> Result<IndexedMesh> {
    let mut cursor = std::io::Cursor::new(file_bytes);
    read_stl(&mut cursor).map_err(|e| anyhow::anyhow!("Failed to read STL file: {}", e))
}

#[allow(dead_code)]
pub fn open_gltf_file(file_bytes: Vec<u8>) -> Result<Gltf> {
    Gltf::from_slice(&file_bytes).map_err(|e| anyhow::anyhow!("Failed to read GLTF file: {}", e))
}

#[allow(dead_code)]
pub async fn load_texture(
    _file_bytes: Vec<u8>,
    device: &wgpu::Device,
    _queue: &wgpu::Queue,
) -> anyhow::Result<texture::Texture> {
    Ok(texture::Texture {
        texture: device.create_texture(&wgpu::TextureDescriptor {
            label: Some("placeholder_texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        }),
        view: device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("placeholder_texture"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                view_formats: &[],
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            })
            .create_view(&wgpu::TextureViewDescriptor::default()),
        sampler: device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            compare: None,
            lod_min_clamp: 0.0,
            lod_max_clamp: 100.0,
            ..Default::default()
        }),
    })
}

#[allow(dead_code)]
pub async fn load_model(
    _file_bytes: Vec<u8>,
    _device: &wgpu::Device,
    _queue: &wgpu::Queue,
    _layout: &wgpu::BindGroupLayout,
) -> anyhow::Result<model::Model> {
    Ok(model::Model {
        meshes: vec![],
        materials: vec![],
    })
}

#[allow(dead_code)]
pub fn build_model_from_stl(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mesh: &stl_io::IndexedMesh,
) -> model::Model {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let mut index = 0;
    for face in &mesh.faces {
        let normal = [face.normal[0], face.normal[1], face.normal[2]];
        for &v_idx in &face.vertices {
            let v = mesh.vertices[v_idx];
            vertices.push(model::ModelVertex {
                position: [v[0], v[1], v[2]],
                tex_coords: [0.0, 0.0],
                normal,
            });
            indices.push(index);
            index += 1;
        }
    }

    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("STL Vertex Buffer"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });

    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("STL Index Buffer"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    });

    let texture_size = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let diffuse_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("blue_texture"),
        size: texture_size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &diffuse_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &[0, 0, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        texture_size,
    );

    let diffuse_texture_view = diffuse_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let diffuse_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });

    let texture = texture::Texture {
        texture: diffuse_texture,
        view: diffuse_texture_view,
        sampler: diffuse_sampler,
    };

    let material = model::Material {
        name: "Standard Blue".to_string(),
        diffuse_texture: Some(texture),
        bind_group: None,
    };

    let wgpu_mesh = model::Mesh {
        name: "STL Mesh".to_string(),
        vertex_buffer,
        index_buffer,
        num_elements: indices.len() as u32,
        material: 0,
    };

    model::Model {
        meshes: vec![wgpu_mesh],
        materials: vec![material],
    }
}

pub fn parse_hex_color(hex: &str) -> anyhow::Result<[f32; 4]> {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 && hex.len() != 8 {
        return Err(anyhow::anyhow!(
            "Invalid hex color format. Expected #RRGGBB or #RRGGBBAA"
        ));
    }

    let r = u8::from_str_radix(&hex[0..2], 16)? as f32 / 255.0;
    let g = u8::from_str_radix(&hex[2..4], 16)? as f32 / 255.0;
    let b = u8::from_str_radix(&hex[4..6], 16)? as f32 / 255.0;
    let a = if hex.len() == 8 {
        u8::from_str_radix(&hex[6..8], 16)? as f32 / 255.0
    } else {
        1.0
    };

    Ok([r, g, b, a])
}
