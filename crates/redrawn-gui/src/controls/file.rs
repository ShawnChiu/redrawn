//! Choosing and opening HLSL files for Tint and animations, and starting from a built-in example.
use super::choice::{Menu, Named};
use super::row::{Parts, Row};
use super::{button, code, wrong};
use crate::model::{Gesture, Leaf, Refused, Scope, Shown, Value};
use crate::theme::{SMALL, dip, theme};
use crate::words::{W, say, t};
use gpui::{AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _};
use gpui::{
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Task, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

type Beside = Rc<dyn Fn(&App) -> AnyElement>;

/// Which kind of HLSL file a setting uses, and which built-in example fits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tint,
    Open,
    Close,
    Move,
    Resize,
    Transition,
}

impl Kind {
    fn example(self) -> (&'static str, &'static str) {
        match self {
            Kind::Tint => (
                "colours",
                include_str!("../../../../docs/examples/shaders/colours.hlsl"),
            ),
            Kind::Open => (
                "open",
                include_str!("../../../../docs/examples/shaders/open/zoom.hlsl"),
            ),
            Kind::Close => (
                "close",
                include_str!("../../../../docs/examples/shaders/open/zoom.hlsl"),
            ),
            Kind::Move => (
                "move",
                include_str!("../../../../docs/examples/shaders/move/glide.hlsl"),
            ),
            Kind::Resize => (
                "resize",
                include_str!("../../../../docs/examples/shaders/resize/crop.hlsl"),
            ),
            Kind::Transition => (
                "transition",
                include_str!("../../../../docs/examples/shaders/transition/spread.hlsl"),
            ),
        }
    }
}

/// As redrawn-config recognises a file name.
pub fn is_hlsl(name: &str) -> bool {
    name.to_lowercase().ends_with(".hlsl")
}

/// Where redrawn looks for a file named in `config.toml`.
pub fn disk_path(folder: &Path, name: &str) -> PathBuf {
    folder.join(name)
}

/// The name to write into `config.toml` for a file the user picked, or why it cannot be used.
pub fn prepare_path(folder: &Path, picked: &Path) -> Result<String, W> {
    let full = match picked.is_absolute() {
        true => picked.to_path_buf(),
        false => folder.join(picked),
    };
    let Some(file_name) = full.file_name().and_then(|name| name.to_str()) else {
        return Err(W::FileNotUsed);
    };
    if !is_hlsl(file_name) {
        return Err(W::NotHlsl);
    }
    if !full.is_file() {
        return Err(W::FileNotFound);
    }
    let stored = match !folder.as_os_str().is_empty() {
        true => relative_to(folder, &full).unwrap_or(full),
        false => full,
    };
    to_toml_path(&stored).ok_or(W::FileNotUsed)
}

fn relative_to(folder: &Path, file: &Path) -> Option<PathBuf> {
    if let Ok(rel) = file.strip_prefix(folder) {
        return Some(rel.to_path_buf());
    }
    // Canonical paths handle case differences, 8.3 short names and symlinks on Windows.
    let base = fs::canonicalize(folder).ok()?;
    let target = fs::canonicalize(file).ok()?;
    target.strip_prefix(&base).ok().map(Path::to_path_buf)
}

fn to_toml_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let text = text
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!("//{rest}"))
        .or_else(|| text.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| text.to_string());
    let text = text.replace('\\', "/");
    is_hlsl(&text).then_some(text)
}

/// Copies a fitting example beside `config.toml` under a free name, never overwriting an existing file.
pub fn copy_example(folder: &Path, kind: Kind) -> io::Result<String> {
    if !folder.as_os_str().is_empty() {
        fs::create_dir_all(folder)?;
    }
    let (stem, text) = kind.example();
    for n in 1u32..=10_000 {
        let name = match n {
            1 => format!("{stem}.hlsl"),
            _ => format!("{stem}-{n}.hlsl"),
        };
        let path = folder.join(&name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if let Err(e) = file.write_all(text.as_bytes()) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(name);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
}

/// The single HLSL file active for this setting, if any.
fn current_file(leaf: Leaf, shown: &Shown) -> Option<String> {
    let [Value::Text(name)] = shown.values()[..] else {
        return None;
    };
    if is_hlsl(name) {
        return Some(name.clone());
    }
    // A shader passed via `--shader` may have any ending.
    if leaf.name() == "shader" && !matches!(name.as_str(), "" | "warm" | "dim" | "invert" | "gray")
    {
        return Some(name.clone());
    }
    None
}

/// A choice row whose menu also lets the user pick an HLSL file or start from an example.
pub struct FileChoice {
    row: Row,
    kind: Kind,
    menu: Entity<Menu>,
    beside: Option<Beside>,
    wrong: Option<W>,
    seen: (Scope, Shown),
    picking: Option<Task<()>>,
}

impl FileChoice {
    pub fn new(
        row: Row,
        kind: Kind,
        named: Named,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = cx.weak_entity();
        let for_example = this.clone();
        let named = named
            .extra(W::FromFile, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.pick(cx));
            })
            .extra(W::StartFromExample, move |_, cx| {
                let _ = for_example.update(cx, |this, cx| this.start_example(cx));
            });
        let choices = named.of(&row);
        let menu = cx.new(|cx| Menu::new(choices, window, cx));
        let seen = (row.state.read(cx).scope(), row.shown(cx));
        Self {
            row,
            kind,
            menu,
            beside: None,
            wrong: None,
            seen,
            picking: None,
        }
    }

    /// Something to put right beside the menu button, such as ▶.
    pub fn beside(self, make: impl Fn(&App) -> AnyElement + 'static) -> Self {
        Self {
            beside: Some(Rc::new(make)),
            ..self
        }
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        if self.row.is_locked(cx) {
            return;
        }
        let Some(paths) = self.row.state.read(cx).reach.pick_file(cx) else {
            return;
        };
        let scope = self.row.state.read(cx).scope();
        self.picking = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.use_file(&path, scope, cx));
            }
        }));
    }

    fn use_file(&mut self, picked: &Path, scope: Scope, cx: &mut Context<Self>) {
        let state = self.row.state.read(cx);
        if state.scope() != scope || state.is_locked() {
            return;
        }
        let folder = state.model().folder().to_path_buf();
        match prepare_path(&folder, picked) {
            Ok(name) => self.apply_name(name, cx),
            Err(why) => {
                self.wrong = Some(why);
                self.seen = (self.row.state.read(cx).scope(), self.row.shown(cx));
                cx.notify();
            }
        }
    }

    fn start_example(&mut self, cx: &mut Context<Self>) {
        if self.row.is_locked(cx) {
            return;
        }
        let folder = self.row.state.read(cx).model().folder().to_path_buf();
        match copy_example(&folder, self.kind) {
            Ok(name) => self.apply_name(name, cx),
            Err(_) => {
                self.wrong = Some(W::ExampleNotSaved);
                self.seen = (self.row.state.read(cx).scope(), self.row.shown(cx));
                cx.notify();
            }
        }
    }

    fn apply_name(&mut self, name: String, cx: &mut Context<Self>) {
        let set = self.row.state.update(cx, |state, cx| {
            state.set(self.row.leaf, Value::text(name), Gesture::Once, cx)
        });
        self.wrong = match set {
            Ok(()) | Err(Refused::Broken) => None,
            Err(_) => Some(W::FileNotUsed),
        };
        self.seen = (self.row.state.read(cx).scope(), self.row.shown(cx));
        cx.notify();
    }

    fn file_strip(&self, file_name: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let leaf = self.row.leaf.name();
        let theme = theme(cx);
        let is_locked = self.row.is_locked(cx);
        let folder = self.row.state.read(cx).model().folder();
        let full_path = disk_path(folder, &file_name);
        let exists = full_path.is_file();
        // The menu shows the name alone, and the message below a file that is not there says all of it.
        let is_elsewhere = file_name.contains(['/', '\\']);
        let path = (exists && is_elsewhere).then(|| {
            code(div())
                .debug_selector(move || format!("{leaf} path"))
                .min_w_0()
                .max_w_full()
                .text_size(dip(SMALL))
                .line_height(dip(17.))
                .text_color(theme.dim)
                .child(file_name.clone())
        });
        let open_state = self.row.state.clone();
        let open_path = full_path.clone();
        let open = button(
            SharedString::from(format!("{leaf}-open")),
            t(W::OpenInEditor, cx),
            theme.card,
            cx,
        )
        .debug_selector(move || format!("{leaf} open"))
        .disabled(!exists)
        .when(!exists, |b| b.opacity(0.45))
        .on_click(move |_, _, cx| {
            open_state.read(cx).reach.open_file(&open_path, cx);
        });
        let choose = button(
            SharedString::from(format!("{leaf}-choose")),
            t(W::ChooseAnother, cx),
            theme.card,
            cx,
        )
        .debug_selector(move || format!("{leaf} choose"))
        .disabled(is_locked)
        .when(is_locked, |b| b.opacity(0.45))
        .on_click(cx.listener(|this, _, _, cx| this.pick(cx)));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(open)
            .child(choose);
        let missing = (!exists).then(|| {
            // Own id so its alert never collides with a pick error in `Row::draw`.
            div()
                .id(SharedString::from(format!("{leaf}-missing")))
                .debug_selector(move || format!("{leaf} missing"))
                .child(wrong(say(W::FileMissing, &[("name", &file_name)], cx), cx))
        });
        div()
            .debug_selector(move || format!("{leaf} file"))
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(6.))
            .pt(px(8.))
            .children(path)
            .child(actions)
            .children(missing)
    }
}

impl Render for FileChoice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = (self.row.state.read(cx).scope(), self.row.shown(cx));
        if now != self.seen {
            self.seen = now;
            self.wrong = None;
        }
        let menu_line = match &self.beside {
            Some(beside) => div()
                .flex()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(self.menu.clone()))
                .child(beside(cx))
                .into_any_element(),
            None => self.menu.clone().into_any_element(),
        };
        let file = current_file(self.row.leaf, &self.seen.1);
        let below = match file {
            Some(name) => div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(menu_line)
                .child(self.file_strip(name, cx))
                .into_any_element(),
            None => menu_line,
        };
        let parts = Parts {
            below: Some(below),
            wrong: self.wrong.map(|word| t(word, cx)),
            ..Default::default()
        };
        self.row.draw(parts, &self.menu.read(cx).focus, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("redrawn-file-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn prepares_relative_and_external_hlsl_paths_and_refuses_bad_ones() {
        let folder = temp_dir("prep");
        let other = temp_dir("prep-other");
        let direct = folder.join("mine.hlsl");
        let nested = folder.join("sub").join("Glow.HLSL");
        let outside = other.join("away.hlsl");
        let wrong_ext = folder.join("notes.txt");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        for f in [&direct, &nested, &outside, &wrong_ext] {
            fs::write(f, "// shader").unwrap();
        }
        assert_eq!(prepare_path(&folder, &direct), Ok("mine.hlsl".into()));
        assert_eq!(prepare_path(&folder, &nested), Ok("sub/Glow.HLSL".into()));
        let external = prepare_path(&folder, &outside).unwrap();
        assert!(external.ends_with("/away.hlsl") && !external.contains('\\'));
        assert_eq!(disk_path(&folder, &external), PathBuf::from(&external));
        assert!(disk_path(&folder, &external).is_file());
        assert_eq!(prepare_path(&folder, &wrong_ext), Err(W::NotHlsl));
        assert_eq!(
            prepare_path(&folder, &folder.join("missing.hlsl")),
            Err(W::FileNotFound)
        );
        let _ = fs::remove_dir_all(&folder);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn copy_example_uses_free_names_and_never_overwrites() {
        let folder = temp_dir("example");
        let mine = "// user's own file";
        fs::write(folder.join("open.hlsl"), mine).unwrap();
        let first = copy_example(&folder, Kind::Open).unwrap();
        assert_eq!(first, "open-2.hlsl");
        assert_eq!(fs::read_to_string(folder.join("open.hlsl")).unwrap(), mine);
        assert!(
            fs::read_to_string(folder.join(&first))
                .unwrap()
                .contains("Window(uv)")
        );
        let second = copy_example(&folder, Kind::Open).unwrap();
        assert_eq!(second, "open-3.hlsl");
        let _ = fs::remove_dir_all(&folder);
    }
}
