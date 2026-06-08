// src/lib.rs
use cgmath::EuclideanSpace;
use eframe::egui;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::prelude::*;
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::window::Window;

mod camera;
mod gui;
mod model;
mod texture;
mod utils;

pub use camera::{Camera, CameraController, CameraUniform};

pub const OPENGL_TO_WGPU_MATRIX: cgmath::Matrix4<f32> = cgmath::Matrix4::new(
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0,
);

pub struct State {
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    surface: wgpu::Surface<'static>,
    window: Arc<Window>,
    background_color: [f32; 4],

    // Egui state
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    multi_touch: gui::MultiTouch,

    // 3D State
    camera: Camera,
    camera_controller: CameraController,
    camera_uniform: CameraUniform,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    render_pipeline: wgpu::RenderPipeline,
    depth_texture: texture::Texture,
    loaded_model: Option<model::Model>,
    original_camera: Camera,
    file_bytes: Vec<u8>,
}

impl State {
    async fn new(
        window: Arc<Window>,
        file_bytes: Vec<u8>,
        camera_position: [f32; 3],
        camera_rotation: f32,
        background_color: [f32; 4],
    ) -> anyhow::Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::default();

        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .unwrap();

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
                memory_hints: Default::default(),
                ..Default::default()
            })
            .await
            .unwrap();

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        let max_tex_dim = device.limits().max_texture_dimension_2d;

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1).min(max_tex_dim),
            height: size.height.max(1).min(max_tex_dim),
            present_mode: surface_caps.present_modes[0],
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        // Setup egui
        let egui_ctx = egui::Context::default();
        egui_extras::install_image_loaders(&egui_ctx);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui_ctx.viewport_id(),
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            config.format,
            egui_wgpu::RendererOptions::default(),
        );

        // Load STL model
        let loaded_model = if !file_bytes.is_empty() {
            match utils::open_stl_file(file_bytes.clone()) {
                Ok(indexed_mesh) => {
                    log::info!("STL file loaded successfully");
                    Some(utils::build_model_from_stl(&device, &queue, &indexed_mesh))
                }
                Err(e) => {
                    log::warn!("Failed to load STL: {}", e);
                    None
                }
            }
        } else {
            log::info!("No file bytes provided");
            None
        };

        // Create Camera with the provided position and rotation
        // The camera rotates around the Y-axis (azimuth) while always looking at (0,0,0)
        // Convert rotation angle from degrees to radians
        let rotation_rad: cgmath::Rad<f32> = cgmath::Deg(camera_rotation).into();

        // Apply rotation around Y-axis to the camera position
        let rotation_matrix = cgmath::Matrix3::from_angle_y(rotation_rad);
        let eye_offset = rotation_matrix
            * cgmath::Vector3::new(camera_position[0], camera_position[1], camera_position[2]);

        let camera = Camera {
            eye: cgmath::Point3::from_vec(eye_offset),
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
            up: cgmath::Vector3::unit_y(),
            aspect: config.width as f32 / config.height as f32,
            fovy: 45.0,
            znear: 0.1,
            zfar: 500.0,
        };

        let mut camera_uniform = CameraUniform::new();
        camera_uniform.update_view_proj(&camera);

        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Camera Buffer"),
            contents: bytemuck::cast_slice(&[camera_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("camera_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bind_group"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // Create depth texture
        let depth_texture =
            texture::Texture::create_depth_texture(&device, &config, Some("depth_texture"));

        // Create render pipeline
        let render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Render Pipeline Layout"),
                bind_group_layouts: &[Some(&camera_bind_group_layout)],
                immediate_size: 0,
            });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Render Pipeline"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[<model::ModelVertex as model::Vertex>::desc()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: texture::Texture::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        Ok(Self {
            device,
            queue,
            config,
            surface,
            window,
            background_color,
            egui_ctx,
            egui_state,
            egui_renderer,
            multi_touch: gui::MultiTouch::default(),
            camera,
            camera_controller: CameraController::new(0.01),
            camera_uniform,
            camera_buffer,
            camera_bind_group,
            render_pipeline,
            depth_texture,
            loaded_model,
            original_camera: camera,
            file_bytes,
        })
    }

    fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            let max_tex_dim = self.device.limits().max_texture_dimension_2d;
            self.config.width = new_size.width.min(max_tex_dim);
            self.config.height = new_size.height.min(max_tex_dim);
            self.surface.configure(&self.device, &self.config);
            self.depth_texture = texture::Texture::create_depth_texture(
                &self.device,
                &self.config,
                Some("depth_texture"),
            );
            self.camera.aspect = self.config.width as f32 / self.config.height as f32;
        }
    }

    fn reset_camera(&mut self) {
        self.camera = self.original_camera;
        self.camera_controller = CameraController::new(0.01);
        self.camera_uniform.update_view_proj(&self.camera);
        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[self.camera_uniform]),
        );
    }

    fn download_file(file_bytes: &[u8]) {
        use js_sys::Uint8Array;
        log::info!("download_file called with {} bytes", file_bytes.len());

        if let Some(window) = web_sys::window() {
            log::info!("Got window object");
            let array = Uint8Array::from(file_bytes);
            let parts = js_sys::Array::new();
            parts.push(&array);

            if let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence(&parts) {
                log::info!("Created blob");
                if let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) {
                    log::info!("Created object URL: {}", url);
                    if let Some(document) = window.document() {
                        log::info!("Got document");
                        if let Ok(link) = document.create_element("a") {
                            log::info!("Created anchor element");
                            let _ = link.set_attribute("href", &url);
                            let _ = link.set_attribute("download", "model.stl");
                            if let Some(html_elem) = link.dyn_ref::<web_sys::HtmlElement>() {
                                log::info!("Clicking download link");
                                html_elem.click();
                            }
                        }
                    }
                    let _ = web_sys::Url::revoke_object_url(&url);
                } else {
                    log::warn!("Failed to create object URL");
                }
            } else {
                log::warn!("Failed to create blob");
            }
        } else {
            log::warn!("No window object found");
        }
    }

    fn render(&mut self) -> Result<(), ()> {
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated => return Err(()),
            wgpu::CurrentSurfaceTexture::Lost => return Err(()),
            _ => return Ok(()),
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Render Encoder"),
            });

        let r = self.background_color[0] as f64;
        let g = self.background_color[1] as f64;
        let b = self.background_color[2] as f64;
        let a = self.background_color[3] as f64;

        // Update camera uniform
        self.camera_uniform.update_view_proj(&self.camera);
        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[self.camera_uniform]),
        );

        // 1. Draw 3D Scene
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3D Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_texture.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            render_pass.set_pipeline(&self.render_pipeline);
            render_pass.set_bind_group(0, &self.camera_bind_group, &[]);

            if let Some(model) = &self.loaded_model {
                use model::DrawModel;
                render_pass.draw_model(model);
            }
        }

        // 2. Draw egui UI on top
        let raw_input = self.egui_state.take_egui_input(&self.window);
        self.egui_ctx.begin_pass(raw_input);
        self.multi_touch.ui(&self.egui_ctx); // Your UI from gui.rs
        let full_output = self.egui_ctx.end_pass();

        if self.multi_touch.should_download {
            log::info!(
                "Download handler called, file_bytes length: {}",
                self.file_bytes.len()
            );
            self.multi_touch.should_download = false;
            Self::download_file(&self.file_bytes);
        }

        if self.multi_touch.should_reset {
            self.multi_touch.should_reset = false;
            self.reset_camera();
        }

        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);
        let paint_jobs = self
            .egui_ctx
            .tessellate(full_output.shapes, self.egui_ctx.pixels_per_point());

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, image_delta);
        }

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: self.window.scale_factor() as f32,
        };

        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &paint_jobs,
            &screen_desc,
        );

        {
            let mut render_pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui render pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load, // IMPORTANT: Load over 3D scene
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();

            self.egui_renderer
                .render(&mut render_pass, &paint_jobs, &screen_desc);
        }

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

pub struct Vis3D {
    state: Rc<RefCell<Option<State>>>,
    file_bytes: Vec<u8>,
    camera_position: [f32; 3],
    camera_rotation: f32, // single angle in degrees around Y-axis (azimuth)
    background_color: [f32; 4],
}

impl ApplicationHandler<()> for Vis3D {
    fn resumed(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.state.borrow().is_none() {
            let window = Arc::new(
                _event_loop
                    .create_window(Window::default_attributes())
                    .unwrap(),
            );

            // Append canvas to DOM
            #[cfg(target_arch = "wasm32")]
            {
                use winit::platform::web::WindowExtWebSys;
                web_sys::window()
                    .and_then(|win| win.document())
                    .and_then(|doc| {
                        let canvas = window.canvas().unwrap();
                        doc.body().unwrap().append_child(&canvas).ok()
                    })
                    .expect("Couldn't append canvas to document body.");
            }

            // Async initialize WGPU
            let file_bytes = self.file_bytes.clone();
            let window_clone = window.clone();
            let state_clone = self.state.clone();
            let bg_color = self.background_color;
            let cam_pos = self.camera_position;
            let cam_rot = self.camera_rotation;
            wasm_bindgen_futures::spawn_local(async move {
                match State::new(window_clone.clone(), file_bytes, cam_pos, cam_rot, bg_color).await
                {
                    Ok(new_state) => {
                        *state_clone.borrow_mut() = Some(new_state);
                        window_clone.request_redraw();
                    }
                    Err(e) => {
                        log::error!("Failed to initialize State: {}", e);
                    }
                }
            });
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        let mut state_guard = self.state.borrow_mut();
        let Some(state) = state_guard.as_mut() else {
            return;
        };

        let egui_resp = state.egui_state.on_window_event(&state.window, &event);
        if egui_resp.consumed {
            return;
        }

        // Process camera controller events (mouse drag)
        state.camera_controller.process_events(&event);
        if state.camera_controller.update_camera(&mut state.camera) {
            state.window.request_redraw();
        }

        match event {
            winit::event::WindowEvent::Resized(size) => state.resize(size),
            winit::event::WindowEvent::RedrawRequested => {
                state.window.request_redraw(); // continuous loop
                if let Err(_) = state.render() {
                    state.resize(winit::dpi::PhysicalSize::new(
                        state.config.width,
                        state.config.height,
                    ));
                }
            }
            _ => {}
        }
    }
}

/// WASM function to display a windows 3D visualization of an STL/GLTF file.
/// Inputs:
/// - `file_data`: A Uint8Array containing the binary data of the STL/GLTF file.
/// - `extension`: An optional string indicating the file extension (e.g., "stl" or "gltf").
/// - `camera_position`: A Float32Array [x, y, z] for the camera position.
/// - `camera_rotation`: A single f32 angle in degrees for azimuth rotation around Y-axis.
/// - `background_color`: A hex color string (e.g., "#ffffff" or "#ffffff80").
#[wasm_bindgen]
pub fn display_object(
    file_data: js_sys::Uint8Array,
    _extension: Option<String>,
    camera_position: js_sys::Float32Array,
    camera_rotation: f32,
    background_color_hex: String,
) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    console_log::init_with_level(log::Level::Info).unwrap();

    let file_bytes = file_data.to_vec();

    // Parse hex color
    let bg_color = match utils::parse_hex_color(&background_color_hex) {
        Ok(color) => color,
        Err(e) => {
            log::warn!("Failed to parse background color: {}. Using white.", e);
            [1.0, 1.0, 1.0, 1.0]
        }
    };

    let _event_loop = winit::event_loop::EventLoop::new().unwrap();
    let _vis3d = Vis3D {
        state: Rc::new(RefCell::new(None)),
        file_bytes,
        camera_position: [
            camera_position.get_index(0),
            camera_position.get_index(1),
            camera_position.get_index(2),
        ],
        camera_rotation,
        background_color: bg_color,
    };
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        _event_loop.spawn_app(_vis3d);
    }
    Ok(())
}
