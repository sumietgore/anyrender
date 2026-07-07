use anyrender::{PaintScene, RenderContext, Paint, PaintRef};
#[cfg(feature = "gl")]
use femtovg::renderer::OpenGl;
use femtovg::{Canvas, Color, FillRule, FontId, ImageFilter, ImageFlags, ImageId, Path, PositionedGlyph, RenderTarget, renderer::WGPURenderer};
use kurbo::{Cap, Join};
use rustc_hash::FxHashMap;
use peniko::{Compose, FontData, GradientKind, ImageData, StyleRef};


#[cfg(not(feature = "gl"))]
type Renderer = WGPURenderer;

#[cfg(feature = "gl")]
type Renderer = OpenGl;

fn convert_kurbo_affine(affine: kurbo::Affine) -> femtovg::Transform2D {
    let [a, b, c, d, e, f] = affine.as_coeffs();
    femtovg::Transform2D::new(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32)
}

fn convert_kurbo_shape(shape: &impl kurbo::Shape) -> femtovg::Path {
    let mut path = femtovg::Path::new();

    let circle = shape.as_circle().unwrap_or_default();
    println!("{:?}", circle);
    // println!():
    for el in shape.path_elements(0.) {
        match el {
            kurbo::PathEl::MoveTo(p) => path.move_to(p.x as f32, p.y as f32),
            kurbo::PathEl::LineTo(p) => path.line_to(p.x as f32, p.y as f32),
            kurbo::PathEl::QuadTo(cp, p) => path.quad_to(cp.x as f32, cp.y as f32, p.x as f32, p.y as f32),
            kurbo::PathEl::CurveTo(c1, c2, p) => path.bezier_to(c1.x as f32, c1.y as f32, c2.x as f32, c2.y as f32, p.x as f32, p.y as f32),
            kurbo::PathEl::ClosePath => path.close(),
        }
    }
    path
}

fn convert_anyrender_paint<'a>(paint: impl Into<PaintRef<'a>>,
    canvas: &mut Canvas<Renderer>,
    image_manager: &mut ImageManager<'_>,
    path: Option<&femtovg::Path>) -> femtovg::Paint
{
    let paint = paint.into();

    match paint {
        Paint::Solid(alpha_color) => {
            let [r, g, b, a] = alpha_color.components;

            femtovg::Paint::color(femtovg::Color::rgbaf(r, g, b, a)).with_anti_alias(true)
        },
        Paint::Gradient(gradient_color) => {
            match gradient_color.kind {
                GradientKind::Linear(linear) => {
                    // let paint = femtovg::Paint::linear
                    // femtovg::Paint::linear_gradient_stops(linear.start.x as f32,
                    //     linear.start.y as f32,
                    //     linear.end.x as f32,
                    //     linear.end.y as f32, start_color, end_color)
                    femtovg::Paint::color(Color::rgbaf(0., 0., 0., 0.))
                },
                GradientKind::Radial(radial) => {
                    femtovg::Paint::color(Color::rgbaf(0., 0., 0., 0.))
                },
                GradientKind::Sweep(sweep) => {
                    femtovg::Paint::color(Color::rgbaf(0., 0., 0., 0.))
                },
            }
        },
        Paint::Image(image) => {
            let canvas_id = image_manager.upload_image(image.image, canvas);

            if let Some(path) = path {
                let bbox = canvas.path_bbox(path);
                let a = canvas.transform().inverse().transform_point(bbox.minx, bbox.miny);
                let b = canvas.transform().inverse().transform_point(bbox.maxx, bbox.maxy);

                femtovg::Paint::image(
                    canvas_id,
                    a.0, a.1, b.0 - a.0, b.1 - a.1,
                    0.0,
                    image.sampler.alpha
                )
            } else {
                femtovg::Paint::image(
                    canvas_id,
                    0.0, 0.0, 1.0, 1.0,
                    0.0,
                    image.sampler.alpha
                )
            }
        }
        _ => femtovg::Paint::color(femtovg::Color::rgbaf(0.0, 0.0, 0.0, 0.0)),
    }
}

pub struct FontManager<'a> {
    pub font_cache: &'a mut FxHashMap<u64, FontId>
}

impl<'a> FontManager<'a> {
    pub fn new(font_cache: &'a mut FxHashMap<u64, FontId>) -> Self {
        Self {
            font_cache
        }
    }

    pub fn upload_font(&mut self, font: &FontData, canvas:& mut Canvas<Renderer>) -> FontId{
        let font_id = font.data.id();

        if let Some(cached_id) = self.font_cache.get(&font_id) {
            return *cached_id
        }

        let canvas_id = canvas.add_font_mem(font.data.data()).unwrap();

        canvas_id
    }
}

pub struct ImageManager<'a> {
    pub image_cache: &'a mut FxHashMap<u64, ImageId>
}

impl<'a> ImageManager<'a> {
    pub fn new(
        image_cache: &'a mut FxHashMap<u64, ImageId>
    ) -> Self {
        Self {
            image_cache
        }
    }

    pub (crate) fn upload_image(&mut self, image: &ImageData, canvas: &mut Canvas<Renderer>) -> ImageId{
        let peniko_id = image.data.id();

        if let Some(cached_id) = self.image_cache.get(&peniko_id) {
            return *cached_id
        }

        let flags = ImageFlags::empty();
        let bytes = image.data.data();
        let width = image.width as usize;
        let height = image.height as usize;

        let canvas_id = match image.format {
            peniko::ImageFormat::Rgba8 => {
                let pixels: Vec<femtovg::rgb::RGBA8> = bytes
                    .chunks_exact(4)
                    .map(|chunk| femtovg::rgb::RGBA8 {
                        r: chunk[0],
                        g: chunk[1],
                        b: chunk[2],
                        a: chunk[3],
                    })
                    .collect();
                let img_ref = femtovg::imgref::ImgRef::new(&pixels, width, height);
                canvas.create_image(femtovg::ImageSource::Rgba(img_ref), flags).unwrap()
            }
            peniko::ImageFormat::Bgra8 => {
                // BGRA8: swap B and R channels to RGBA
                let pixels: Vec<femtovg::rgb::RGBA8> = bytes
                    .chunks_exact(4)
                    .map(|chunk| femtovg::rgb::RGBA8 {
                        r: chunk[2],
                        g: chunk[1],
                        b: chunk[0],
                        a: chunk[3],
                    })
                    .collect();
                let img_ref = femtovg::imgref::ImgRef::new(&pixels, width, height);
                canvas.create_image(femtovg::ImageSource::Rgba(img_ref), flags).unwrap()
            },
            _ => {
                // Unsupported format; reinterpret as RGBA
                let pixels: Vec<femtovg::rgb::RGBA8> = bytes
                    .chunks_exact(4)
                    .map(|chunk| femtovg::rgb::RGBA8 {
                        r: chunk[0],
                        g: chunk[1],
                        b: chunk[2],
                        a: chunk[3],
                    })
                    .collect();
                let img_ref = femtovg::imgref::ImgRef::new(&pixels, width, height);
                canvas.create_image(femtovg::ImageSource::Rgba(img_ref), flags).unwrap()
            }
        };

        self.image_cache.insert(peniko_id, canvas_id);

        canvas_id
    }
}

pub struct FemtoVgScenePainter<'a> {
    pub canvas: &'a mut Canvas<Renderer>,
    pub image_manager: &'a mut ImageManager<'a>,
    pub font_manager: &'a mut FontManager<'a>,
    pub width : &'a mut u32,
    pub height: &'a mut u32
}

impl RenderContext for FemtoVgScenePainter<'_> {}

impl PaintScene for FemtoVgScenePainter<'_> {
    fn push_layer(
            &mut self,
            blend: impl Into<peniko::BlendMode>,
            alpha: f32,
            transform: kurbo::Affine,
            clip: &impl kurbo::Shape,
        ) {

            // println!("Canvas push layer");

            self.canvas.save();

            let transform = convert_kurbo_affine(transform);
            self.canvas.set_transform(&transform);

            self.canvas.set_global_alpha(alpha);

            let bounding_box = clip.bounding_box();
            let x = bounding_box.x0 as f32;
            let y = bounding_box.y0 as f32;
            let w = (bounding_box.x1 - bounding_box.x0) as f32;
            let h = (bounding_box.y1 - bounding_box.y0) as f32;

            self.canvas.scissor(x, y, w, h);

            let blend = blend.into();

            let composite_operation = match blend.compose {
                Compose::Clear => femtovg::CompositeOperation::SourceOver,
                Compose::Copy => femtovg::CompositeOperation::Copy,
                Compose::Dest => femtovg::CompositeOperation::DestinationOver,
                Compose::SrcOver => femtovg::CompositeOperation::SourceOver,
                Compose::DestOver => femtovg::CompositeOperation::DestinationOver,
                Compose::SrcIn => femtovg::CompositeOperation::SourceIn,
                Compose::DestIn => femtovg::CompositeOperation::DestinationIn,
                Compose::SrcOut => femtovg::CompositeOperation::SourceOut,
                Compose::DestOut => femtovg::CompositeOperation::DestinationOut,
                Compose::SrcAtop => femtovg::CompositeOperation::Atop,
                Compose::DestAtop => femtovg::CompositeOperation::DestinationAtop,
                Compose::Xor => femtovg::CompositeOperation::Xor,
                Compose::Plus | Compose::PlusLighter => femtovg::CompositeOperation::Lighter
            };

            self.canvas.global_composite_operation(composite_operation);

    }

    fn pop_layer(&mut self) {
        self.canvas.restore();
    }

    fn push_clip_layer(&mut self, transform: kurbo::Affine, clip: &impl kurbo::Shape) {
        self.canvas.save();

        let transform = convert_kurbo_affine(transform);
        self.canvas.set_transform(&transform);

        let bounding_box = clip.bounding_box();
        let x = bounding_box.x0 as f32;
        let y = bounding_box.y0 as f32;
        let w = (bounding_box.x1 - bounding_box.x0) as f32;
        let h = (bounding_box.y1 - bounding_box.y0) as f32;

        self.canvas.scissor(x, y, w, h);
    }

    fn fill<'a>(
            &mut self,
            style: peniko::Fill,
            transform: kurbo::Affine,
            paint: impl Into<PaintRef<'a>>,
            brush_transform: Option<kurbo::Affine>,
            shape: &impl kurbo::Shape,
        ) {
            self.canvas.save();

            let transform = convert_kurbo_affine(transform);
            self.canvas.set_transform(&transform);

            if let Some(brush_transform) = brush_transform {
                let brush_transform = convert_kurbo_affine(brush_transform);
                self.canvas.set_transform(&brush_transform);
            }

            let path = convert_kurbo_shape(shape);

            let fill_rule: FillRule = match style {
                peniko::Fill::EvenOdd => FillRule::EvenOdd,
                peniko::Fill::NonZero => FillRule::NonZero
            };

            let mut femto_paint = convert_anyrender_paint(paint, &mut self.canvas, &mut self.image_manager, Some(&path));

            femto_paint.set_fill_rule(fill_rule);
            femto_paint.set_anti_alias(true);
            femto_paint.set_line_width(0.0);

            self.canvas.fill_path(&path, &femto_paint);

            self.canvas.restore();
    }

    fn stroke<'a>(
            &mut self,
            style: &kurbo::Stroke,
            transform: kurbo::Affine,
            brush: impl Into<anyrender::PaintRef<'a>>,
            brush_transform: Option<kurbo::Affine>,
            shape: &impl kurbo::Shape,
        ) {

            self.canvas.save();

            let transform = convert_kurbo_affine(transform);
            self.canvas.set_transform(&transform);

            if let Some(brush_transform) = brush_transform {
                let brush_transform = convert_kurbo_affine(brush_transform);
                self.canvas.set_transform(&brush_transform);
            }

            let path = convert_kurbo_shape(shape);

            let mut femto_paint = convert_anyrender_paint(brush, &mut self.canvas, &mut self.image_manager, Some(&path));

            femto_paint.set_line_width(style.width as f32);

            let start_line_cap = match style.start_cap {
                Cap::Butt => femtovg::LineCap::Butt,
                Cap::Round => femtovg::LineCap::Round,
                Cap::Square => femtovg::LineCap::Square
            };
            let end_line_cap = match style.end_cap {
                Cap::Butt => femtovg::LineCap::Butt,
                Cap::Round => femtovg::LineCap::Round,
                Cap::Square => femtovg::LineCap::Square
            };

            femto_paint.set_line_cap_start(start_line_cap);
            femto_paint.set_line_cap_end(end_line_cap);

            let join = match style.join {
                Join::Bevel => femtovg::LineJoin::Bevel,
                Join::Round => femtovg::LineJoin::Round,
                Join::Miter => femtovg::LineJoin::Miter
            };

            femto_paint.set_line_join(join);

            femto_paint.set_miter_limit(style.miter_limit as f32);

            self.canvas.stroke_path(&path, &femto_paint);

            self.canvas.restore();

    }

    fn reset(&mut self) {
        self.canvas.clear_rect(0, 0, *self.width, *self.height, Color::white());
        self.canvas.reset();
    }

    fn draw_glyphs<'a, 's: 'a>(
            &'s mut self,
            font: &'a peniko::FontData,
            font_size: f32,
            hint: bool,
            normalized_coords: &'a [anyrender::NormalizedCoord],
            embolden: kurbo::Vec2,
            style: impl Into<peniko::StyleRef<'a>>,
            brush: impl Into<anyrender::PaintRef<'a>>,
            brush_alpha: f32,
            transform: kurbo::Affine,
            glyph_transform: Option<kurbo::Affine>,
            glyphs: impl Iterator<Item = anyrender::Glyph> + Clone,
        ) {

        self.canvas.save();

        let transform = convert_kurbo_affine(transform);
        self.canvas.set_transform(&transform);


        if let Some(glyph_transform) = glyph_transform {
            let glyph_transform = convert_kurbo_affine(glyph_transform);
            self.canvas.set_transform(&glyph_transform);
        }

        let font_id = self.font_manager.upload_font(font, &mut self.canvas);

        let glyphs = glyphs.into_iter().map(|glyph| femtovg::PositionedGlyph {
            x: glyph.x,
            y: glyph.y,
            glyph_id: glyph.id as u16
        });

        let femto_paint = convert_anyrender_paint(brush, &mut self.canvas, &mut self.image_manager, None);

        let style = style.into();

        match style {
            StyleRef::Fill(fill) => {
                let fill_rule = match fill {
                    peniko::Fill::EvenOdd => FillRule::EvenOdd,
                    peniko::Fill::NonZero => FillRule::NonZero
                };

                let femto_paint = femto_paint.with_fill_rule(fill_rule);

                self.canvas.fill_glyph_run(font_id, normalized_coords, glyphs, &femto_paint).unwrap();

            },
            StyleRef::Stroke(stroke) => {
                self.canvas.stroke_glyph_run(font_id, normalized_coords, glyphs, &femto_paint).unwrap();
            }
        }

        self.canvas.restore();
    }


    fn draw_box_shadow(
            &mut self,
            transform: kurbo::Affine,
            rect: kurbo::Rect,
            brush: peniko::Color,
            radius: f64,
            std_dev: f64,
        ) {

        let width = rect.width();
        let height = rect.height();

        let Ok(blurred_image) = self.canvas.create_image_empty(width as usize, height as usize, femtovg::PixelFormat::Rgba8, ImageFlags::PREMULTIPLIED)
        else {
            return;
        };

        let Ok(rect_image) = self.canvas.create_image_empty(width as usize, height as usize, femtovg::PixelFormat::Rgba8, ImageFlags::PREMULTIPLIED)
        else {
            return;
        };


        self.canvas.set_render_target(RenderTarget::Image(rect_image));
        self.canvas.clear_rect(0, 0, width as u32, height as u32, Color::rgbaf(0.0, 0.0, 0.0, 0.0));

        // let path = convert_kurbo_shape(&rect);

        let mut path = Path::new();
        path.rounded_rect(0.0, 0.0, width as f32, height as f32, radius as f32);

        let paint = femtovg::Paint::color(
            Color::rgbaf(brush.components[0],
                brush.components[1],
                brush.components[2],
                brush.components[3]
            )
        );

        self.canvas.fill_path(&path, &paint);

        self.canvas.filter_image(blurred_image, ImageFilter::GaussianBlur { sigma: std_dev as f32 }, rect_image);

        self.canvas.set_render_target(RenderTarget::Screen);

        self.canvas.save();

        let transform = convert_kurbo_affine(transform);
        self.canvas.set_transform(&transform);


        let bbox = self.canvas.path_bbox(&path);

        let a = self.canvas.transform().inverse().transform_point(bbox.minx, bbox.miny);
        let b = self.canvas.transform().inverse().transform_point(bbox.maxx, bbox.maxy);


        let paint = femtovg::Paint::image(blurred_image, a.0, a.1, b.0 - a.0, b.1 - a.1, 0.0, 1.0);

        self.canvas.fill_path(&path, &paint);

        self.canvas.restore();
        // self.canvas.save();

        // let  transform = convert_kurbo_affine(transform);

        // self.canvas.set_transform(&transform);

        // let mut path = femtovg::Path::new();

        // let x = rect.x0 as f32;
        // let y = rect.y0 as f32;
        // let width = rect.x1 as f32 - rect.x0 as f32;
        // let height = rect.y1 as f32 - rect.y0 as f32;

        // path.rounded_rect(x, y, width, height, radius as f32);

        // let color = femtovg::Color::rgbaf(brush.components[0],
        //     brush.components[1],
        //     brush.components[2],
        //     brush.components[3]);

        // let outer_color = Color::rgbaf(0., 0., 0., 0.);

        // let paint = femtovg::Paint::box_gradient(x, y, width, height,
        //     radius as f32, std_dev as f32 * 13.464,
        //     color, outer_color);
        // //
        // // let paint = femtovg::Pain

        // self.canvas.fill_path(&path, &paint);

        // self.canvas.restore();
    }
}
