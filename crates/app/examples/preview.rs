//! Minimal off-screen 3D projection / GPUI image handoff experiment.
use gpui::{
    App, Bounds, Context, ObjectFit, QuitMode, RenderImage, Role, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, img, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use image::{Frame, Rgba, RgbaImage};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const SIDE: u32 = 256;
const BG: Rgba<u8> = Rgba([38, 30, 24, 255]);

/// Render one perspective-projected triangle into a BGRA frame.
fn rasterize(angle: f32) -> RgbaImage {
    let (sin, cos) = angle.sin_cos();
    let points = [(-1.0, -0.85), (1.0, -0.85), (0.0, 1.0)].map(|(x, y)| {
        let depth = 3.2 + x * sin;
        (128.0 + x * cos * 300.0 / depth, 128.0 - y * 300.0 / depth)
    });
    let edge = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| {
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
    };
    let area = edge(points[0], points[1], points[2]);
    let mut buffer = RgbaImage::from_pixel(SIDE, SIDE, BG);
    if area.abs() < 0.001 {
        return buffer;
    }
    // ponytail: a bounded single-triangle CPU rasterizer proves image handoff.
    // Replace it with a proper 3D backend when the real model preview needs it.
    for (x, y, pixel) in buffer.enumerate_pixels_mut() {
        let p = (x as f32 + 0.5, y as f32 + 0.5);
        let weights = [
            edge(points[1], points[2], p) / area,
            edge(points[2], points[0], p) / area,
            edge(points[0], points[1], p) / area,
        ];
        if weights.iter().all(|weight| *weight >= 0.0) {
            // RenderImage expects BGRA bytes, even though Frame uses RgbaImage.
            *pixel = Rgba([
                (130.0 + 100.0 * weights[0]) as u8,
                (90.0 + 140.0 * weights[1]) as u8,
                (50.0 + 160.0 * weights[2]) as u8,
                255,
            ]);
        }
    }
    buffer
}

struct Preview {
    step: u32,
    image: Arc<RenderImage>,
    raster_micros: u128,
    renders: u32,
}

impl Preview {
    fn frame(step: u32) -> (Arc<RenderImage>, u128) {
        let start = Instant::now();
        let buffer = rasterize((step as f32 * 15.0).to_radians());
        let image = Arc::new(RenderImage::new([Frame::new(buffer)]));
        (image, start.elapsed().as_micros())
    }

    fn new(window: &mut Window, cx: &mut Context<Self>, smoke: bool) -> Self {
        let (image, raster_micros) = Self::frame(0);
        if smoke {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let first = this.update_in(cx, |view, window, cx| {
                    let initial_size = window.viewport_size();
                    let initial_renders = view.renders;
                    view.rotate(window, cx);
                    window.resize(size(px(560.0), px(440.0)));
                    (initial_size, initial_renders)
                });
                let Ok((initial_size, initial_renders)) = first else {
                    eprintln!("SMOKE FAIL: preview window unavailable");
                    std::process::exit(1);
                };
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let result = this.update_in(cx, |view, window, _cx| {
                    let changed_size = window.viewport_size() != initial_size;
                    let rendered = view.renders > initial_renders && initial_renders > 0;
                    let passed = changed_size && rendered && view.step == 1;
                    println!(
                        "SMOKE {}: frames {}, rotated {}, resized {}, CPU frame {} us",
                        if passed { "PASS" } else { "FAIL" },
                        view.renders,
                        view.step,
                        changed_size,
                        view.raster_micros
                    );
                    if !passed {
                        std::process::exit(1);
                    }
                    window.remove_window();
                });
                if let Err(error) = result {
                    eprintln!("SMOKE FAIL: {error}");
                    std::process::exit(1);
                }
            })
            .detach();
        }
        Self {
            step: 0,
            image,
            raster_micros,
            renders: 0,
        }
    }

    fn rotate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = (self.step + 1) % 24;
        let (image, time) = Self::frame(self.step);
        let old = std::mem::replace(&mut self.image, image);
        if let Err(error) = window.drop_image(old) {
            eprintln!("Preview image release: {error}");
        }
        self.raster_micros = time;
        cx.notify();
    }
}

impl Render for Preview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_4()
            .bg(rgb(0x15191f))
            .text_color(rgb(0xe5eaf0))
            .child("3D preview prototype — CPU projection, GPUI image")
            .child(
                img(self.image.clone())
                    .size(px(256.0))
                    .object_fit(ObjectFit::Contain),
            )
            .child(format!(
                "Angle: {}° · CPU frame: {} µs",
                self.step * 15,
                self.raster_micros
            ))
            .child(
                div()
                    .id("rotate")
                    .role(Role::Button)
                    .aria_label("Rotate triangle")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(0x315e86))
                    .cursor_pointer()
                    .on_click(cx.listener(|view, _, window, cx| view.rotate(window, cx)))
                    .child("Rotate 15°"),
            )
    }
}

fn main() {
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(480.0), px(400.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("wow.export — Preview Prototype".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |window, cx| cx.new(|cx| Preview::new(window, cx, smoke)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_triangle_changes_with_rotation() {
        let face = rasterize(0.0);
        let rotated = rasterize(45.0_f32.to_radians());
        let edge = rasterize(90.0_f32.to_radians());
        assert_eq!(face.dimensions(), (SIDE, SIDE));
        assert!(face.pixels().any(|pixel| *pixel != BG));
        assert_ne!(face, rotated);
        assert!(edge.pixels().all(|pixel| *pixel == BG));
    }
}
