//! niri-pad — un bloc-notes posé sur le bureau de niri.
//!
//! La fenêtre est une surface wlr-layer-shell (par défaut sur la couche
//! `bottom` : au-dessus du fond d'écran, sous les fenêtres). Le texte est
//! sauvegardé automatiquement dans `$XDG_DATA_HOME/niri-pad/<nom>.txt`.
//!
//! 100 % Rust : iced + iced_layershell, sans GTK.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, io, process};

use iced::widget::text_editor;
use iced::widget::text_editor::{Binding, Content, KeyPress};
use iced::widget::{column, container, row, text};
use iced::{
    Background, Border, Color, Element, Event, Length, Subscription, Task, Theme, event, keyboard,
    mouse, time,
};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings};
use iced_layershell::{application, to_layer_message};

const SAVE_DELAY: Duration = Duration::from_millis(500);

// ───────────────────────────── Options ─────────────────────────────

#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

struct Config {
    name: String,
    corner: Corner,
    width: u32,
    height: u32,
    margin: i32,
    layer: Layer,
    font_size: f32,
}

const USAGE: &str = "\
niri-pad — bloc-notes posé sur le bureau de niri

USAGE: niri-pad [OPTIONS]

OPTIONS:
  -n, --name NOM       nom de la note (un fichier par note)   [défaut: notes]
  -p, --pos COIN       top-left | top-right | bottom-left | bottom-right
                                                             [défaut: top-right]
  -W, --width PX       largeur                               [défaut: 360]
  -H, --height PX      hauteur                               [défaut: 420]
  -m, --margin PX      marge par rapport aux bords           [défaut: 24]
  -l, --layer COUCHE   background | bottom | top             [défaut: bottom]
  -s, --size PX        taille du texte                       [défaut: 15]
  -h, --help           affiche cette aide

Raccourcis : Ctrl+S sauvegarde, Échap rend le clavier aux fenêtres.";

fn die(msg: &str) -> ! {
    eprintln!("niri-pad : {msg}\n\n{USAGE}");
    process::exit(2);
}

fn parse_args() -> Config {
    let mut cfg = Config {
        name: "notes".into(),
        corner: Corner::TopRight,
        width: 360,
        height: 420,
        margin: 24,
        layer: Layer::Bottom,
        font_size: 15.0,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut val = || {
            args.next()
                .unwrap_or_else(|| die(&format!("{arg} attend une valeur")))
        };
        fn num<T: std::str::FromStr>(flag: &str, v: String) -> T {
            v.parse()
                .unwrap_or_else(|_| die(&format!("{flag} : nombre invalide « {v} »")))
        }
        match arg.as_str() {
            "-n" | "--name" => cfg.name = val(),
            "-p" | "--pos" => {
                cfg.corner = match val().as_str() {
                    "top-left" => Corner::TopLeft,
                    "top-right" => Corner::TopRight,
                    "bottom-left" => Corner::BottomLeft,
                    "bottom-right" => Corner::BottomRight,
                    other => die(&format!("position inconnue « {other} »")),
                }
            }
            "-W" | "--width" => cfg.width = num(&arg, val()),
            "-H" | "--height" => cfg.height = num(&arg, val()),
            "-m" | "--margin" => cfg.margin = num(&arg, val()),
            "-s" | "--size" => cfg.font_size = num(&arg, val()),
            "-l" | "--layer" => {
                cfg.layer = match val().as_str() {
                    "background" => Layer::Background,
                    "bottom" => Layer::Bottom,
                    "top" => Layer::Top,
                    other => die(&format!("couche inconnue « {other} »")),
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                process::exit(0);
            }
            other => die(&format!("option inconnue « {other} »")),
        }
    }
    if cfg.name.is_empty() || cfg.name.contains(['/', '\0']) || cfg.name.starts_with('.') {
        die("nom de note invalide");
    }
    cfg
}

// ───────────────────────────── Fichier ─────────────────────────────

fn data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| die("ni XDG_DATA_HOME ni HOME ne sont définis"))
        .join("niri-pad")
}

/// Écriture atomique : fichier temporaire puis renommage.
fn save(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("txt.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

// ───────────────────────────── Application ─────────────────────────────

struct Pad {
    title: String,
    path: PathBuf,
    content: Content,
    font_size: f32,
    /// Instant de la dernière modification non encore sauvegardée.
    dirty_since: Option<Instant>,
    status: String,
    /// Vrai quand Échap a rendu le clavier aux fenêtres.
    released: bool,
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Edit(text_editor::Action),
    Tick,
    SaveNow,
    Release,
    Clicked,
}

impl Pad {
    fn new(cfg: &Config) -> Self {
        let path = data_dir().join(format!("{}.txt", cfg.name));
        let (text, status) = match fs::read_to_string(&path) {
            Ok(t) => (t, String::new()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), String::new()),
            Err(e) => (String::new(), format!("lecture impossible : {e}")),
        };
        Self {
            title: cfg.name.clone(),
            path,
            content: Content::with_text(&text),
            font_size: cfg.font_size,
            dirty_since: None,
            status,
            released: false,
        }
    }

    fn flush(&mut self) {
        if self.dirty_since.take().is_some() {
            self.status = match save(&self.path, &self.content.text()) {
                Ok(()) => "enregistré".into(),
                Err(e) => format!("⚠ {e}"),
            };
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Edit(action) => {
                let is_edit = action.is_edit();
                self.content.perform(action);
                if is_edit {
                    self.dirty_since = Some(Instant::now());
                    self.status = "…".into();
                }
            }
            Message::Tick => {
                if self.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DELAY) {
                    self.flush();
                }
            }
            Message::SaveNow => self.flush(),
            Message::Release => {
                // Rend le clavier aux fenêtres normales.
                self.flush();
                self.released = true;
                return Task::done(Message::KeyboardInteractivityChange(
                    KeyboardInteractivity::None,
                ));
            }
            Message::Clicked if self.released => {
                self.released = false;
                return Task::done(Message::KeyboardInteractivityChange(
                    KeyboardInteractivity::OnDemand,
                ));
            }
            _ => {}
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let header = row![
            text(&self.title)
                .size(self.font_size)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85))
                .width(Length::Fill),
            text(&self.status)
                .size(self.font_size * 0.8)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.45)),
        ];

        let editor = text_editor(&self.content)
            .placeholder("Écris ici…")
            .on_action(Message::Edit)
            .size(self.font_size)
            .height(Length::Fill)
            .padding(4)
            .key_binding(key_binding)
            .style(|_theme, _status| text_editor::Style {
                background: Background::Color(Color::TRANSPARENT),
                border: Border::default(),
                placeholder: Color::from_rgba(1.0, 1.0, 1.0, 0.35),
                value: Color::from_rgba(1.0, 1.0, 1.0, 0.92),
                selection: Color::from_rgba(0.54, 0.71, 0.97, 0.40),
            });

        container(column![header, editor].spacing(6))
            .padding([10, 12])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgba8(30, 30, 40, 0.80))),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                    width: 1.0,
                    radius: 14.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    fn subscription(&self) -> Subscription<Message> {
        let clicks = event::listen_with(|ev, _status, _id| match ev {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Message::Clicked),
            _ => None,
        });
        if self.dirty_since.is_some() {
            Subscription::batch([clicks, time::every(Duration::from_millis(200)).map(|_| Message::Tick)])
        } else {
            clicks
        }
    }
}

fn key_binding(kp: KeyPress) -> Option<Binding<Message>> {
    use keyboard::key::Named;
    match &kp.key {
        keyboard::Key::Character(c) if kp.modifiers.command() && c.eq_ignore_ascii_case("s") => {
            Some(Binding::Custom(Message::SaveNow))
        }
        keyboard::Key::Named(Named::Escape) => Some(Binding::Sequence(vec![
            Binding::Unfocus,
            Binding::Custom(Message::Release),
        ])),
        keyboard::Key::Named(Named::Tab) if !kp.modifiers.shift() => {
            Some(Binding::Insert('\t'))
        }
        _ => Binding::from_key_press(kp),
    }
}

fn main() -> Result<(), iced_layershell::Error> {
    let cfg = parse_args();

    let anchor = match cfg.corner {
        Corner::TopLeft => Anchor::Top | Anchor::Left,
        Corner::TopRight => Anchor::Top | Anchor::Right,
        Corner::BottomLeft => Anchor::Bottom | Anchor::Left,
        Corner::BottomRight => Anchor::Bottom | Anchor::Right,
    };
    let m = cfg.margin;
    let settings = Settings {
        layer_settings: LayerShellSettings {
            anchor,
            layer: cfg.layer,
            exclusive_zone: 0,
            size: Some((cfg.width, cfg.height)),
            margin: (m, m, m, m), // haut, droite, bas, gauche
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            ..Default::default()
        },
        antialiasing: true,
        ..Default::default()
    };

    application(
        move || Pad::new(&cfg),
        || String::from("niri-pad"),
        Pad::update,
        Pad::view,
    )
    .subscription(Pad::subscription)
    .theme(|_: &Pad| Theme::Dark)
    .style(|_: &Pad, _: &Theme| iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: Color::WHITE,
    })
    .settings(settings)
    .run()
}
