//! Per-movie display transforms. mpv pan values are fractions of the
//! scaled picture size, not the size of the surrounding letterbox.
use super::*;
use crate::commands::{Command, VideoAspect};

#[derive(Default)]
pub(super) struct Picture {
    rotation: i32,
    pan: [f64; 2],
    dragged: bool,
}

struct Geometry {
    canvas: [f64; 2],
    fit: [f64; 2],
    scale: f64,
}

impl Geometry {
    fn new(canvas: [f64; 2], width: f64, height: f64) -> Self {
        let scale = (canvas[0] / width).min(canvas[1] / height);
        Self {
            canvas,
            fit: [width * scale, height * scale],
            scale,
        }
    }
    fn pan(&self, offset: [f64; 2], zoom: f64) -> [f64; 2] {
        std::array::from_fn(|axis| {
            let size = self.fit[axis] * zoom;
            let limit = (0.5 - self.canvas[axis] / (2. * size)).max(0.);
            offset[axis].clamp(-limit, limit)
        })
    }
}

impl Movie {
    // The GPU output applies the remaining display rotation after dwidth
    // and dheight. Software filters can already have baked it into pixels.
    pub(super) fn display_dimensions(&self) -> Option<(u64, u64)> {
        let w = self.properties["dwidth"].as_u64().filter(|n| *n > 0)?;
        let h = self.properties["dheight"].as_u64().filter(|n| *n > 0)?;
        if matches!(
            self.properties["video-out-params/rotate"].as_u64(),
            Some(90 | 270)
        ) {
            Some((h, w))
        } else {
            Some((w, h))
        }
    }

    fn geometry(&self, canvas: [f64; 2]) -> Geometry {
        let [w, h] = self
            .display_dimensions()
            .map(|(w, h)| [w as f64, h as f64])
            .unwrap_or(canvas);
        Geometry::new(canvas, w, h)
    }
    fn pan_to(&mut self, offset: [f64; 2]) {
        for (axis, name) in ["video-pan-x", "video-pan-y"].into_iter().enumerate() {
            if self.picture.pan[axis] != offset[axis] {
                self.set(name, offset[axis]);
            }
        }
        self.picture.pan = offset;
    }
    fn zoom_to(&mut self, geometry: &Geometry, steps: f64, anchor: [f64; 2]) {
        let steps = steps.clamp(-8., 12.);
        let old = 1.25_f64.powf(self.status.zoom);
        let new = 1.25_f64.powf(steps);
        let pan = std::array::from_fn(|i| {
            self.picture.pan[i] + anchor[i] * (1. / new - 1. / old) / geometry.fit[i]
        });
        self.status.zoom = steps;
        self.set("video-zoom", new.log2());
        self.pan_to(geometry.pan(pan, new));
        self.feedback(&format!("Zoom  {:.0}% of fit", new * 100.));
    }
}

impl Viewer {
    fn movie_area(&self) -> ([f64; 2], [f64; 2]) {
        let (x, y, w, h) = self.model().active_canvas();
        let px = |v: f32| (v * self.scale) as f64;
        (
            [px(w).max(1.), px(h).max(1.)],
            [px(x + w / 2.), px(y + h / 2.)],
        )
    }
    pub fn video_picture(&mut self, cmd: Command) {
        let (area, _) = self.movie_area();
        let Some(m) = self.movie.as_mut().filter(|m| m.status.ready) else {
            return;
        };
        let g = m.geometry(area);
        match cmd {
            Command::Click(Button::ZoomIn) => m.zoom_to(&g, m.status.zoom + 1., [0.; 2]),
            Command::Click(Button::ZoomOut) => m.zoom_to(&g, m.status.zoom - 1., [0.; 2]),
            Command::Fit => m.zoom_to(&g, 0., [0.; 2]),
            Command::Actual => m.zoom_to(&g, -g.scale.log(1.25), [0.; 2]),
            Command::Click(turn @ (Button::Left | Button::Right)) => {
                let delta = if turn == Button::Left { -90 } else { 90 };
                m.picture.rotation = (m.picture.rotation + delta).rem_euclid(360);
                m.set("video-rotate", m.picture.rotation);
                m.pan_to([0.; 2]);
                m.feedback(&format!("Rotation  {}°", m.picture.rotation));
            }
            Command::Aspect(ratio) => {
                m.status.aspect = ratio;
                m.set(
                    "video-aspect-override",
                    match ratio {
                        VideoAspect::Original => -1.,
                        VideoAspect::Wide => 16. / 9.,
                        VideoAspect::Classic => 4. / 3.,
                        VideoAspect::Square => 1.,
                        VideoAspect::Cinema => 2.39,
                    },
                );
                m.pan_to([0.; 2]);
                m.feedback(&format!("Aspect ratio  {}", ratio.label()));
            }
            _ => {}
        }
    }
    pub fn zoom_video(&mut self, steps: f32, point: (f32, f32)) {
        let (area, center) = self.movie_area();
        if let Some(m) = &mut self.movie
            && m.status.ready
        {
            m.zoom_to(
                &m.geometry(area),
                m.status.zoom + steps as f64,
                [point.0 as f64 - center[0], point.1 as f64 - center[1]],
            );
        }
    }
    pub fn resize_video_picture(&mut self, w: i32, h: i32) {
        if let Some(m) = &mut self.movie
            && m.picture.pan != [0., 0.]
            && w > 0
            && h > 0
        {
            let geometry = m.geometry([w as f64, h as f64]);
            m.pan_to(geometry.pan(m.picture.pan, 1.25_f64.powf(m.status.zoom)));
        }
    }
    pub fn start_video_drag(&mut self, point: (f32, f32)) {
        if let Some(m) = &mut self.movie {
            self.drag = Some(point);
            m.picture.dragged = false;
        }
    }
    pub fn video_click(&self) -> bool {
        self.drag.is_some() && self.movie.as_ref().is_some_and(|m| !m.picture.dragged)
    }
    pub fn drag_video(&mut self, x: f32, y: f32) {
        let (area, _) = self.movie_area();
        if let Some(m) = &mut self.movie
            && let Some((ox, oy)) = self.drag
        {
            let delta = [x - ox, y - oy];
            if !m.picture.dragged && delta.iter().all(|d| d.abs() < 3. * self.scale) {
                return;
            }
            m.picture.dragged = true;
            self.drag = Some((x, y));
            let g = m.geometry(area);
            let zoom = 1.25_f64.powf(m.status.zoom);
            let pan =
                std::array::from_fn(|i| m.picture.pan[i] + delta[i] as f64 / (g.fit[i] * zoom));
            m.pan_to(g.pan(pan, zoom));
        }
    }
}

#[test]
fn zoomed_drag_does_not_pause_and_fit_clears_pan() {
    let mut v = Viewer::new(std::ptr::null_mut(), true);
    v.resize(910, 620, 96, false);
    let (session, commands) = Session::record_commands();
    let mut movie = Movie {
        session: Some(session),
        ..Movie::default()
    };
    movie.status.ready = true;
    v.movie = Some(movie);
    v.video_picture(Command::Click(Button::ZoomIn));
    v.start_video_drag((100., 100.));
    v.drag_video(101., 101.);
    assert!(v.video_click());
    v.drag_video(180., 150.);
    assert!(!v.video_click());
    v.video_picture(Command::Fit);
    v.video_picture(Command::Click(Button::Left));
    v.video_picture(Command::Aspect(VideoAspect::Classic));
    let sent: Vec<_> = commands.try_iter().collect();
    assert!(
        sent.iter()
            .any(|cmd| cmd[1] == "video-pan-x" && cmd[2].as_f64().unwrap() > 0.)
    );
    assert!(sent.contains(&json!(["set_property", "video-pan-x", 0.])));
    assert!(sent.contains(&json!(["set_property", "video-rotate", 270])));
    assert!(sent.contains(&json!(["set_property", "video-aspect-override", 4. / 3.])));
    assert!(sent.iter().all(|cmd| cmd[1] != "pause"));
}

#[test]
fn rotation_changes_the_pan_axis_and_reported_size() {
    let mut m = Movie {
        properties: json!({"dwidth": 1280, "dheight": 720}),
        ..Movie::default()
    };
    assert_eq!(m.display_dimensions(), Some((1280, 720)));
    for turn in [90, 270] {
        m.properties["video-out-params/rotate"] = json!(turn);
        assert_eq!(m.display_dimensions(), Some((720, 1280)));
        assert_eq!(m.geometry([1280., 720.]).pan([1., 1.], 2.), [0., 0.25]);
    }
    m.properties["video-out-params/rotate"] = json!(0);
    assert_eq!(m.geometry([1280., 720.]).pan([1., 1.], 2.), [0.25, 0.25]);
}

#[test]
fn pan_clamps_the_scaled_picture_independently_of_black_bars() {
    let landscape = Geometry::new([800., 800.], 1600., 800.);
    assert_eq!(landscape.fit, [800., 400.]);
    assert_eq!(landscape.pan([1., 1.], 2.), [0.25, 0.]);
    assert_eq!(landscape.pan([-1., 1.], 4.), [-0.375, 0.25]);
    let portrait = Geometry::new([800., 800.], 800., 1600.);
    assert_eq!(portrait.pan([-1., 1.], 2.), [0., 0.25]);
    assert_eq!(portrait.pan([-1., 1.], 1.), [0., 0.]);
}

#[test]
fn zoom_retains_the_cursor_anchor_and_fit_recenters() {
    let g = Geometry::new([800., 400.], 1600., 800.);
    let mut m = Movie::default();
    m.zoom_to(&g, 1., [200., -100.]);
    assert!((m.picture.pan[0] + 0.05).abs() < 1e-6);
    assert!((m.picture.pan[1] - 0.05).abs() < 1e-6);
    m.zoom_to(&g, 0., [0.; 2]);
    assert_eq!(m.picture.pan, [0., 0.]);
}
