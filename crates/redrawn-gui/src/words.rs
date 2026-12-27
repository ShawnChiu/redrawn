//! Every word that the panel says, in both languages. Nowhere else is any.
use crate::model::Language;
use gpui::{App, Global, SharedString};
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tongue {
    Chinese,
    English,
}

impl Global for Tongue {}

macro_rules! words {
    ($($name:ident: $chinese:literal, $english:literal;)*) => {
        /// {0} and {1} stand for what `say` is given.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum W { $($name),* }

        const TABLE: &[[&str; 2]] = &[$([$chinese, $english]),*];
    };
}

words! {
    // The frame of the panel.
    Redrawn: "redrawn", "redrawn";
    On: "開", "On";
    Off: "關", "Off";
    Power: "重畫視窗", "Redraw windows";
    Says: "{0}：{1}", "{0}: {1}";
    Part: "{0}，{1}", "{0}, {1}";
    Or: "／", " / ";
    Close: "關閉面板", "Close panel";
    Undo: "復原", "Undo";
    Redo: "重做", "Redo";
    UndoWhat: "復原：{0}（Ctrl+Z）", "Undo: {0} (Ctrl+Z)";
    RedoWhat: "重做：{0}（Ctrl+Y）", "Redo: {0} (Ctrl+Y)";
    Peek: "按住看原樣", "Hold to see original";
    // States of the whole panel.
    Paused: "已關閉重畫，桌面是 Windows 原本的樣子。", "Redrawing is off. You see windows as Windows draws them.";
    Stopped: "redrawn 沒有在執行", "redrawn is not running";
    StoppedMore: "設定照樣會存，但桌面上看不到改變。", "Settings are still saved, but nothing changes on the desktop.";
    Unreachable: "連不上 redrawn", "redrawn cannot be reached";
    OtherVersion: "redrawn 是另一個版本，請重新啟動它", "redrawn is of another version. Start it again.";
    FileWrong: "config.toml 第 {0} 行有錯", "There is a mistake in line {0} of config.toml";
    FileUnreadable: "讀不到 config.toml", "config.toml cannot be read";
    FileWrongMore: "視窗維持上一次正確的樣子。改好並存檔後，就能在這裡繼續調整。", "Windows keep their last good look. Correct the file and save it, then you can go on here.";
    NotUtf8: "檔案要存成 UTF-8", "The file has to be saved as UTF-8";
    NotSaved: "config.toml 存不了，會再試", "config.toml cannot be saved. The panel will try again.";
    Lost: "config.toml 在別處改過，這裡還沒存的改動沒有留下。", "config.toml was changed elsewhere. What was not saved here yet is gone.";
    // Scopes and rules.
    Scopes: "要調整哪些視窗", "Windows to adjust";
    All: "所有視窗", "All windows";
    AllMore: "規則另外設定的除外", "Except where a rule says otherwise";
    Rules: "規則", "Rules";
    LowerWin: "下面的優先", "Lower ones win";
    NoRules: "還沒有規則。規則讓某些視窗有自己的樣子，例如某個程式，或沒有焦點的視窗。", "No rules yet. A rule gives some windows a look of their own, such as those of one program, or those without the focus.";
    Windows: "現在有 {0} 個視窗", "{0} windows now";
    OneWindow: "現在有 1 個視窗", "1 window now";
    NoWindow: "現在沒有視窗", "No window now";
    NowFor: "現在是 {0}", "Now for {0}";
    NowMany: "現在是 {0} 等 {1} 個視窗", "Now for {0} and {1} more";
    // Names of conditions.
    Every: "每個視窗", "Every window";
    ManyPrograms: "{0} 等 {1} 個", "{0} and {1} more";
    WithFocus: "有焦點", "With focus";
    WithoutFocus: "沒有焦點", "Without focus";
    DarkWindows: "深色視窗", "Dark windows";
    LightWindows: "淺色視窗", "Light windows";
    Hours: "{0} 點到 {1} 點", "{0}:00 to {1}:00";
    Title: "標題「{0}」", "Title “{0}”";
    Join: "・", " · ";
    // Where a value is from.
    BuiltIn: "內建", "Built in";
    From: "來自{0}", "From {0}";
    Nth: "第 {0} 條規則", "Rule {0}";
    SameTime: "跟著上面的時間", "Same as the time above";
    Follows: "跟著全部的動畫", "Same as all animations";
    Varies: "依視窗而定：{0}", "Depends on the window: {0}";
    VariesOnly: "依視窗而定", "Depends on the window";
    Several: "多個", "Mixed";
    WillBeOne: "改了之後，這些視窗都用同一個值。", "Once you change it, it is the same for all of these windows.";
    Reset: "還原{0}，回到{1}", "Reset {0} to {1}";
    ResetOnly: "還原{0}", "Reset {0}";
    LaterOne: "{0}有自己的值", "{0} has its own value";
    LaterMany: "有 {0} 條規則有自己的值", "{0} rules have their own value";
    Quoted: "「{0}」", "“{0}”";
    // Pages.
    Shape: "形狀", "Shape";
    Glass: "玻璃", "Glass";
    Colour: "顏色", "Colour";
    Motion: "動畫", "Motion";
    Advanced: "進階", "Advanced";
    // The page Shape.
    Corner: "圓角形狀", "Corner shape";
    Squareness: "方圓程度", "Squareness";
    Inward: "內凹", "Inward";
    Squarer: "方", "Square";
    DrawnHasNone: "自己畫的角沒有方圓程度。要調整的話，先在上面選一個形狀。", "A corner that you drew has no squareness. To adjust it, choose a shape above first.";
    Radius: "圓角大小", "Corner size";
    Round: "圓形", "Round";
    Squircle: "方圓形（超橢圓）", "Squircle";
    Square: "直角", "Square";
    Bevel: "斜切", "Bevel";
    Scoop: "內凹", "Scoop";
    Notch: "缺角", "Notch";
    Superellipse: "超橢圓 {0}", "Superellipse {0}";
    Drawn: "自己畫的", "Drawn";
    FourCorners: "四個角不同", "Four different corners";
    Custom: "自訂…", "Custom…";
    Border: "邊框寬度", "Border width";
    BorderColour: "邊框顏色", "Border colour";
    Top: "上", "Top";
    Bottom: "下", "Bottom";
    OneColour: "上下用同一個顏色", "Same colour at the top and the bottom";
    Hue: "色相", "Hue";
    Strength: "濃淡", "Strength";
    Brightness: "明暗", "Brightness";
    Opaque: "不透明", "Opacity";
    Code: "色碼", "Code";
    Shadow: "陰影", "Shadow";
    ShadowOpacity: "陰影濃度", "Shadow strength";
    ShadowSize: "陰影柔和度", "Shadow softness";
    ShadowY: "陰影往下移", "Shadow distance down";
    OwnCorner: "自己畫的角（SVG 路徑）", "Your own corner (SVG path)";
    OwnCornerMore: "畫左上角，從左邊畫到上邊。其他三個角會照著翻轉。", "Draw the upper left corner, from the left side to the top. The others are its mirror images.";
    Four: "四個角分開設定", "Each corner on its own";
    UpperLeft: "左上", "Upper left";
    UpperRight: "右上", "Upper right";
    LowerRight: "右下", "Lower right";
    LowerLeft: "左下", "Lower left";
    Gap: "角比 Windows 的還尖，角落可能露出縫。邊框設 3 可以蓋住。", "This corner is sharper than that of Windows, so there may be a gap. A border of 3 hides it.";
    HideGap: "邊框設 3", "Set border to 3";
    // Mistakes in fields. The last sentence says what still counts.
    NotInRange: "要是 {0} 到 {1} 的數字。現在仍是 {2}。", "Has to be a number from {0} to {1}. It is still {2}.";
    NoCorner: "要是從左邊畫到上邊的路徑，例如 M0,1 C0,0.3 0.3,0 1,0", "Has to be a path from the left side to the top, such as M0,1 C0,0.3 0.3,0 1,0";
    NoColour: "要像 #ff8000 或 #ff800080", "Has to be like #ff8000 or #ff800080";
}

impl W {
    fn in_tongue(self, tongue: Tongue) -> &'static str {
        TABLE[self as usize][tongue as usize]
    }
}

pub fn t(word: W, cx: &App) -> SharedString {
    word.in_tongue(tongue(cx)).into()
}

/// The word with something in the place of {0}, {1} and so on.
pub fn say(word: W, with: &[&str], cx: &App) -> SharedString {
    filled(word.in_tongue(tongue(cx)), with).into()
}

/// All of them with an "or" in between.
pub fn or(all: &[String], cx: &App) -> String {
    all.join(W::Or.in_tongue(tongue(cx)))
}

fn filled(text: &str, with: &[&str]) -> String {
    let mut parts = text.split('{');
    let mut all = parts.next().unwrap_or_default().to_string();
    for part in parts {
        // What is put in may have braces itself, so nothing is looked for in it.
        let (place, rest) = part.split_once('}').unwrap_or_default();
        let place: usize = place.parse().unwrap_or(usize::MAX);
        all.push_str(with.get(place).unwrap_or(&""));
        all.push_str(rest);
    }
    all
}

pub fn tongue(cx: &App) -> Tongue {
    *cx.global()
}

/// Everything is said in it at once.
pub fn speak(language: Language, cx: &mut App) {
    let tongue = match language {
        Language::English => Tongue::English,
        Language::TraditionalChinese => Tongue::Chinese,
        Language::System => of_windows(),
    };
    cx.set_global(tongue);
    cx.refresh_windows();
}

fn of_windows() -> Tongue {
    let (mut count, mut length) = (0, 64);
    let mut names = [0u16; 64];
    let to = Some(PWSTR(names.as_mut_ptr()));
    // Names with a zero after each. Without room for all of them there are none, and it is English.
    let _ = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, to, &mut length) };
    let first = names.split(|c| *c == 0).next().unwrap_or_default();
    of_name(&String::from_utf16_lossy(first))
}

fn of_name(name: &str) -> Tongue {
    let name = name.to_ascii_lowercase();
    let traditional = ["zh-tw", "zh-hk", "zh-mo", "zh-hant"];
    match traditional.iter().any(|one| name.starts_with(one)) {
        true => Tongue::Chinese,
        false => Tongue::English,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_are_complete() {
        let places = |text: &str| {
            let mut all: Vec<_> = text.split('{').skip(1).map(|part| &part[..1]).collect();
            all.sort();
            all.join(" ")
        };
        for [chinese, english] in TABLE {
            assert!(!chinese.is_empty() && !english.is_empty());
            assert_eq!(places(chinese), places(english), "{english}");
            assert!(
                english
                    .chars()
                    .all(|c| !('\u{3000}'..'\u{a000}').contains(&c))
            );
            // A half-width mark in Chinese text would have been forgotten.
            let is_chinese = chinese
                .chars()
                .any(|c| ('\u{4e00}'..'\u{a000}').contains(&c));
            assert!(
                !is_chinese || !chinese.contains([':', '?', '!', ';']),
                "{chinese}"
            );
        }
    }

    #[test]
    fn words_are_filled_in_once() {
        assert_eq!(filled("{1} of {0}", &["{1}", "a"]), "a of {1}");
        assert_eq!(filled("none", &["a"]), "none");
    }

    #[test]
    fn only_traditional_chinese_is_chinese() {
        for name in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant", "zh-Hant-TW"] {
            assert_eq!(of_name(name), Tongue::Chinese);
        }
        for name in ["en-US", "zh-CN", "zh-Hans-SG", "ja-JP", ""] {
            assert_eq!(of_name(name), Tongue::English);
        }
    }
}
