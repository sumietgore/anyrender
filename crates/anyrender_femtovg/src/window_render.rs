use std::sync::Arc;
use anyrender::{WindowRenderer, RenderContext, WindowHandle};
#[cfg(feature = "gl")]
use femtovg::renderer::OpenGl;
use femtovg::{Canvas, Color, FontId, ImageId, renderer::WGPURenderer};
use rustc_hash::FxHashMap;
use wgpu::{PresentMode, TextureFormat};
use wgpu_context::{DeviceHandle, SurfaceRenderer, WGPUContext, SurfaceRendererConfiguration};
use crate::scene::{FemtoVgScenePainter, FontManager, ImageManager};
use debug_timer::debug_timer;

const DEFAULT_TEXTURE_FORMAT: TextureFormat = TextureFormat::Bgra8Unorm;

#[cfg(not(feature = "gl"))]
type Renderer = WGPURenderer;

#[cfg(feature = "gl")]
type Renderer = OpenGl;


enum RenderState {
    Active(ActiveRenderState),
    Suspended
}

pub struct ActiveRenderState {
    canvas: Canvas<Renderer>,
    render_surface: SurfaceRenderer<'static>,
}

pub struct FemtoVgWindowRenderer {
    render_state: RenderState,
    wgpu_context: WGPUContext,
    window_handle: Option<Arc<dyn WindowHandle>>,
    width: Option<u32>,
    height: Option<u32>,
    dpi: Option<f32>,
    image_cache: FxHashMap<u64, ImageId>,
    font_cache: FxHashMap<u64, FontId>
}

impl RenderContext for FemtoVgWindowRenderer{}

impl FemtoVgWindowRenderer{
    pub fn new() -> Self {
        let wgpu_context = WGPUContext::new();
        let render_state = RenderState::Suspended;
        Self {
            render_state,
            wgpu_context,
            window_handle: None,
            width: None,
            height: None,
            dpi: None,
            image_cache: FxHashMap::default(),
            font_cache: FxHashMap::default()
        }
    }
}

impl WindowRenderer for FemtoVgWindowRenderer {
    type ScenePainter<'a> = FemtoVgScenePainter<'a>
        where
            Self: 'a;

        fn resume<F: FnOnce() + 'static>(
                &mut self,
                window: Arc<dyn WindowHandle>,
                width: u32,
                height: u32,
                on_ready: F,
            ) {

                if !matches!(self.render_state, RenderState::Suspended) {
                    return;
                }

                println!("Window resume");



                self.window_handle = Some(window.clone());
                self.width = Some(width);
                self.height = Some(height);
                self.dpi = Some(1.0);

                let surface = self
                    .wgpu_context
                    .create_surface(window)
                    .expect("Error creating surface");
                let instance = self.wgpu_context.instance.clone();
                let extra_features = self.wgpu_context.extra_features();
                let override_limits = self.wgpu_context.override_limits();
                let existing_device_handle = self
                    .wgpu_context
                    .find_compatible_device_handle(Some(&surface));

                let dpi = self.dpi.unwrap_or(72.0);

                let render_state = pollster::block_on(async move {
                    let device_handle = match existing_device_handle {
                        Some(device_handle) => device_handle,
                        None => DeviceHandle::new_from_compatible_surface(
                            instance,
                            Some(&surface),
                            extra_features,
                            override_limits).await.expect("Failed to create device_handle.")
                    };

                    let render_surface = SurfaceRenderer::new(
                        surface,
                        SurfaceRendererConfiguration {
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                            formats: vec![DEFAULT_TEXTURE_FORMAT],
                            width,
                            height,
                            present_mode: PresentMode::AutoVsync,
                            desired_maximum_frame_latency: 2,
                            alpha_mode: wgpu::CompositeAlphaMode::Auto,
                            view_formats: vec![],
                        },
                        None,
                        device_handle,
                    )
                    .expect("Error creating SurfaceRenderer");

                    let device = render_surface.device_handle.device.clone();
                    let queue = render_surface.device_handle.queue.clone();

                    let renderer = WGPURenderer::new(device, queue);

                    let mut canvas  = Canvas::new(renderer).expect("Failed to create canvas");
                    canvas.clear_rect(0, 0, width, height, Color::rgbaf(255.0, 255.0, 255.0, 1.0));

                    canvas.set_size(width, height, dpi);

                    let active_render_state = ActiveRenderState {
                        canvas: canvas,
                        render_surface: render_surface,
                    };

                    RenderState::Active(active_render_state)


                });

                self.render_state = render_state;

                on_ready()
        }

        fn complete_resume(&mut self) -> bool {
            true
        }

        fn set_size(&mut self, width: u32, height: u32) {
            let dpi_factor = self.dpi.unwrap_or(72.0);
            if let RenderState::Active(active) = &mut self.render_state {

                active.canvas.set_size(width, height, dpi_factor);
                active.render_surface.resize(width, height);
            }
            self.height = Some(height);
            self.width = Some(width);
        }

        fn is_pending(&self) -> bool {
            false
        }

        fn is_active(&self) -> bool {
            matches!(self.render_state, RenderState::Active { .. })
        }

        fn suspend(&mut self) {
            self.render_state = RenderState::Suspended;
        }

        fn render<F: FnOnce(&mut Self::ScenePainter<'_>)>(&mut self, draw_fn: F) {

            let RenderState::Active(state) = &mut self.render_state else {
                return;
            };

            debug_timer!(timer, feature = "log_frame_times");

            // println!("Window render");

            state.canvas.clear_rect(0, 0, self.width.unwrap_or(0), self.height.unwrap_or(0), Color::white());

            let mut image_manager = ImageManager {
                image_cache: &mut self.image_cache
            };

            let mut font_manager = FontManager {
                font_cache: &mut self.font_cache
            };

            draw_fn(&mut FemtoVgScenePainter {
                canvas: &mut state.canvas,
                image_manager: &mut image_manager,
                font_manager: &mut font_manager,
                width: &mut self.width.unwrap_or(0),
                height: &mut self.height.unwrap_or(0),

            });

            let surface_texture = state.render_surface.ensure_current_surface_texture().unwrap();

            let commands = state.canvas.flush_to_output(&surface_texture.texture);

            state.render_surface.device_handle.queue.submit(commands);

            state.render_surface.maybe_blit_and_present();

            timer.print_times("femtog: ");

        }
}
