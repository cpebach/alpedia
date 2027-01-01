//! 窓の出来事（winit）：窓を作り、入力を Event に直してためる。View::pump が取り出す。

use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use super::gfx::Gfx;

/// 入力の 1 つ（もとの Python の (種類, a, b, n) と同じ並び）。
///
/// 種類 `kind`：
/// - `"key:<名前>"`：a=1 押した / 0 離した、n=くり返し（1 ならキーを押しっぱなしで来た物）
/// - `"text:<文字>"`：文字の入力（IME の確定も）
/// - `"mouse"`：a, b=マウスの動き（grab(true) のときだけ）
/// - `"cursor"`：a, b=窓の中のマウスの位置（画素）
/// - `"button"`：a=1 押した / 0 離した、n=ボタン（0 左・1 右・2 真ん中・3 ほか）
/// - `"wheel"`：a=回した量（上が正）
/// - `"touch:start"` / `"touch:move"` / `"touch:end"`：a, b=位置（画素）、n=指の番号
/// - `"resize"`：a, b=窓の新しい大きさ（画素）
/// - `"focus"`：a=1 窓が前に来た / 0 離れた
/// - `"close"`：窓を閉じようとした
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: String,
    pub a: f64,
    pub b: f64,
    pub n: i64,
}

impl Event {
    pub fn new(kind: impl Into<String>, a: f64, b: f64, n: i64) -> Self {
        Event { kind: kind.into(), a, b, n }
    }
}

#[derive(Default)]
pub(super) struct App {
    pub(super) gfx: Option<Gfx>,
    pub(super) err: Option<String>,
    pub(super) events: Vec<Event>,
    pub(super) title: String,
    pub(super) size: (u32, u32),
    pub(super) vsync: bool,
    pub(super) grab: bool,
    pub(super) hidden: bool,
}

pub(super) fn key_name(k: &Key) -> String {
    match k {
        Key::Character(c) => c.to_lowercase(),
        Key::Named(n) => match n {
            NamedKey::Space => "space".into(),
            NamedKey::Escape => "escape".into(),
            NamedKey::Enter => "enter".into(),
            NamedKey::Shift => "shift".into(),
            NamedKey::Control => "control".into(),
            NamedKey::Alt => "alt".into(),
            NamedKey::Tab => "tab".into(),
            NamedKey::Backspace => "backspace".into(),
            NamedKey::ArrowUp => "up arrow".into(),
            NamedKey::ArrowDown => "down arrow".into(),
            NamedKey::ArrowLeft => "left arrow".into(),
            NamedKey::ArrowRight => "right arrow".into(),
            other => format!("{other:?}").to_lowercase(),
        },
        _ => String::new(),
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() || self.err.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(self.size.0, self.size.1))
            .with_visible(!self.hidden);
        match el.create_window(attrs) {
            Ok(w) => {
                w.set_ime_allowed(true);
                match Gfx::new(Arc::new(w), self.vsync) {
                    Ok(g) => self.gfx = Some(g),
                    Err(e) => self.err = Some(e),
                }
            }
            Err(e) => self.err = Some(e.to_string()),
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => self.events.push(Event::new("close", 0.0, 0.0, 0)),
            WindowEvent::Resized(s) => {
                if let Some(g) = self.gfx.as_mut() {
                    g.resize(s.width, s.height);
                }
                self.events.push(Event::new("resize", s.width as f64, s.height as f64, 0));
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.events.push(Event::new("cursor", position.x, position.y, 0));
            }
            WindowEvent::Touch(t) => {
                // 指：touch:start / touch:move / touch:end（位置は窓の画素、n は指の番号）
                let ph = match t.phase {
                    winit::event::TouchPhase::Started => "touch:start",
                    winit::event::TouchPhase::Moved => "touch:move",
                    _ => "touch:end",
                };
                self.events.push(Event::new(ph, t.location.x, t.location.y, t.id as i64));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // 文字の入力（名前・プログラムなど）
                if event.state == ElementState::Pressed {
                    if let Some(t) = &event.text {
                        let t = t.as_str();
                        if !t.chars().any(|c| c.is_control()) {
                            self.events.push(Event::new(format!("text:{t}"), 0.0, 0.0, 0));
                        }
                    }
                }
                let name = key_name(&event.logical_key);
                if !name.is_empty() {
                    let down = event.state == ElementState::Pressed;
                    self.events.push(Event::new(format!("key:{name}"), if down { 1.0 } else { 0.0 }, 0.0, event.repeat as i64));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => 3,
                };
                self.events.push(Event::new("button", if state == ElementState::Pressed { 1.0 } else { 0.0 }, 0.0, b));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                self.events.push(Event::new("wheel", dy, 0.0, 0));
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => self.events.push(Event::new(format!("text:{t}"), 0.0, 0.0, 0)),
            WindowEvent::Focused(f) => self.events.push(Event::new("focus", if f { 1.0 } else { 0.0 }, 0.0, 0)),
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, ev: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = ev {
            if self.grab {
                self.events.push(Event::new("mouse", delta.0, delta.1, 0));
            }
        }
    }
}
