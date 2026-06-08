use cgmath;
use cgmath::InnerSpace;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub eye: cgmath::Point3<f32>,
    pub target: cgmath::Point3<f32>,
    pub up: cgmath::Vector3<f32>,
    pub aspect: f32,
    pub fovy: f32,
    pub znear: f32,
    pub zfar: f32,
}

pub struct CameraController {
    speed: f32,
    zoom_speed: f32,
    is_drag_rotating: bool,
    last_mouse_pos: (f64, f64),
    dx: f64,
    dy: f64,
    scroll_amount: f32,
    is_ctrl_pressed: bool,
    azimuth: f32,
    elevation: f32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

impl Camera {
    #[allow(dead_code)]
    pub fn build_view_projection_matrix(&self) -> cgmath::Matrix4<f32> {
        let view = cgmath::Matrix4::look_at_rh(self.eye, self.target, self.up);
        let proj = cgmath::perspective(cgmath::Deg(self.fovy), self.aspect, self.znear, self.zfar);
        proj * view
    }
}

impl CameraUniform {
    pub fn new() -> Self {
        use cgmath::Matrix4;
        Self {
            view_proj: Matrix4::from_scale(1.0).into(),
        }
    }

    pub fn update_view_proj(&mut self, camera: &Camera) {
        self.view_proj = camera.build_view_projection_matrix().into();
    }
}

impl CameraController {
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            zoom_speed: 1.5,
            is_drag_rotating: false,
            last_mouse_pos: (0.0, 0.0),
            dx: 0.0,
            dy: 0.0,
            scroll_amount: 0.0,
            is_ctrl_pressed: false,
            azimuth: 0.0,
            elevation: 0.0,
        }
    }

    pub fn process_events(&mut self, event: &winit::event::WindowEvent) -> bool {
        match event {
            winit::event::WindowEvent::ModifiersChanged(modifiers) => {
                self.is_ctrl_pressed = modifiers.state().control_key();
                false
            }
            winit::event::WindowEvent::MouseWheel { delta, .. } => {
                if self.is_ctrl_pressed {
                    let scroll_y = match delta {
                        winit::event::MouseScrollDelta::LineDelta(_, y) => *y,
                        winit::event::MouseScrollDelta::PixelDelta(pos) => pos.y as f32 * 0.01,
                    };
                    self.scroll_amount += scroll_y;
                    true
                } else {
                    false
                }
            }
            winit::event::WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                self.is_drag_rotating = *state == winit::event::ElementState::Pressed;
                true
            }
            winit::event::WindowEvent::CursorMoved { position, .. } => {
                if self.is_drag_rotating {
                    self.dx += position.x - self.last_mouse_pos.0;
                    self.dy += position.y - self.last_mouse_pos.1;
                }
                self.last_mouse_pos = (position.x, position.y);
                self.is_drag_rotating
            }
            _ => false,
        }
    }

    pub fn update_camera(&mut self, camera: &mut Camera) -> bool {
        if (!self.is_drag_rotating || (self.dx == 0.0 && self.dy == 0.0))
            && self.scroll_amount == 0.0
        {
            return false;
        }

        let vector = camera.eye - camera.target;
        let mut distance = vector.magnitude();

        if self.scroll_amount != 0.0 {
            distance -= self.scroll_amount * self.zoom_speed;
            distance = distance.max(0.1); // Prevent going through or too close to origin
            self.scroll_amount = 0.0;
        }

        // Update tracked angles
        self.azimuth -= (self.dx as f32) * self.speed;
        self.elevation += (self.dy as f32) * self.speed;

        self.dx = 0.0;
        self.dy = 0.0;

        // Wrap azimuth to stay within [-π, π]
        let pi = std::f32::consts::PI;
        while self.azimuth > pi {
            self.azimuth -= 2.0 * pi;
        }
        while self.azimuth < -pi {
            self.azimuth += 2.0 * pi;
        }

        // Wrap elevation to [-π, π]
        let mut wrapped_elevation = self.elevation;
        while wrapped_elevation > pi {
            wrapped_elevation -= 2.0 * pi;
        }
        while wrapped_elevation < -pi {
            wrapped_elevation += 2.0 * pi;
        }

        // Determine if we are "upside down" based on the wrapped elevation
        let upside_down = wrapped_elevation > pi / 2.0 || wrapped_elevation < -pi / 2.0;

        // When upside down, horizontal mouse movement should rotate the other way
        // to feel natural, but since we already applied self.dx to azimuth above,
        // we just let the math handle the position.

        let x = distance * self.elevation.cos() * self.azimuth.cos();
        let y = distance * self.elevation.sin();
        let z = distance * self.elevation.cos() * self.azimuth.sin();

        camera.eye = camera.target + cgmath::Vector3::new(x, y, z);

        // Flip the up vector when upside down
        camera.up = if upside_down {
            cgmath::Vector3::new(0.0, -1.0, 0.0)
        } else {
            cgmath::Vector3::new(0.0, 1.0, 0.0)
        };

        true
    }
}
