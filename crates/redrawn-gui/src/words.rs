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
    Back: "返回", "Back";
    Peek: "按住看原樣", "Hold to see original";
    // States of the whole panel.
    Paused: "已關閉重畫，桌面是 Windows 原本的樣子。", "Redrawing is off. You see windows as Windows draws them.";
    Stopped: "redrawn 沒有在執行", "redrawn is not running";
    StoppedMore: "設定照樣會存，但桌面上看不到改變。", "Settings are still saved, but nothing changes on the desktop.";
    Start: "啟動 redrawn", "Start redrawn";
    Starting: "正在啟動 redrawn…", "Starting redrawn…";
    StartMissing: "找不到 redrawn.exe。它要和這個面板放在同一個資料夾。", "There is no redrawn.exe. It has to be in the same folder as this panel.";
    StartFailed: "啟動不了：{0}", "It cannot be started: {0}";
    StartSilent: "已經啟動了，但一直沒有回應。", "It was started, but does not answer.";
    Unreachable: "連不上 redrawn", "redrawn cannot be reached";
    Busy: "另一個設定面板正在使用 redrawn", "Another settings panel is using redrawn";
    Stranger: "執行中的 redrawn 不是你啟動的，所以沒有連上它", "The redrawn that is running was not started by you, so the panel stays away from it";
    OtherVersion: "redrawn 是另一個版本，請重新啟動它", "redrawn is of another version. Start it again.";
    FileWrong: "config.toml 第 {0} 行有錯", "There is a mistake in line {0} of config.toml";
    FileUnreadable: "讀不到 config.toml", "config.toml cannot be read";
    FileWrongMore: "視窗維持上一次正確的樣子。改好並存檔後，就能在這裡繼續調整。", "Windows keep their last good look. Correct the file and save it, then you can go on here.";
    NotUtf8: "檔案要存成 UTF-8", "The file has to be saved as UTF-8";
    NotSaved: "config.toml 存不了，會再試", "config.toml cannot be saved. The panel will try again.";
    Lost: "config.toml 在別處改過，這裡還沒存的改動沒有留下。", "config.toml was changed elsewhere. What was not saved here yet is gone.";
    OtherFile: "redrawn 用的是另一個設定檔", "redrawn uses another settings file";
    OtherFileRedrawn: "redrawn：{0}", "redrawn: {0}";
    OtherFilePanel: "這個面板：{0}", "This panel: {0}";
    DismissNotice: "關閉這則提示", "Dismiss notice";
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
    More: "更多", "More";
    LeaveAsIs: "照 Windows 原樣，不重畫", "Leave as Windows draws them";
    PlainOn: "這些視窗照 Windows 原樣，下面的設定先不套用。", "These windows are left as Windows draws them. The settings below have no effect.";
    RedrawAgain: "改回重畫", "Redraw them";
    NowMany: "現在是 {0} 等 {1} 個視窗", "Now for {0} and {1} more";
    MoveUp: "往上移", "Move up";
    MoveDown: "往下移", "Move down";
    Duplicate: "複製", "Duplicate";
    DeleteRule: "刪除規則", "Delete rule";
    EditCondition: "編輯條件", "Edit condition";
    EditConditionMenu: "編輯條件…", "Edit condition…";
    Condition: "條件", "Condition";
    RuleOrder: "規則順序", "Order of rules";
    DuplicateRule: "複製規則", "Duplicate rule";
    RuleMoved: "「{0}」移到第 {1} 個，共 {2} 個", "“{0}” is now {1} of {2}";
    RuleCopied: "已複製「{0}」", "Duplicated “{0}”";
    RuleDeleted: "已刪除「{0}」", "Deleted “{0}”";
    RulesAreArray: "設定檔的規則寫成 rule = [...]，在這裡不能調整順序、複製或刪除；改成 [[rule]] 就可以。", "Rules written as rule = [...] cannot be moved, duplicated or deleted here; write them as [[rule]] instead.";
    // Editing the condition of a rule.
    CondTitle: "這條規則給哪些視窗", "Which windows this rule is for";
    CondSub: "全部符合才算。", "All of these have to be true.";
    CondEvery: "還沒有條件，所以是每個視窗。", "There is no condition yet, so it is for every window.";
    CondProgram: "程式", "Program";
    CondAnyProgram: "任何程式", "Any program";
    CondAddProgram: "加一個程式，例如 zen.exe", "Add a program, such as zen.exe";
    CondOpenPrograms: "選擇開著的程式", "Choose a running program";
    CondRemoveProgram: "拿掉 {0}", "Remove {0}";
    CondTitleRow: "標題", "Title";
    CondTitleText: "標題的文字", "Text of the title";
    CondAny: "都可以", "Any";
    CondIs: "完全是", "Is exactly";
    CondContains: "包含", "Contains";
    CondStarts: "開頭是", "Begins with";
    CondEnds: "結尾是", "Ends with";
    CondFocus: "焦點", "Focus";
    CondWith: "有", "With";
    CondWithout: "沒有", "Without";
    CondShade: "視窗深淺", "Window colour";
    CondTime: "時間", "Time of day";
    CondAnyTime: "任何時間", "Any time";
    CondBetween: "只在某段時間", "Only between";
    CondFrom: "從", "From";
    CondTo: "到", "to";
    CondHour: "{0} 點", "{0}:00";
    CondNow: "現在符合的視窗", "Windows that match now";
    CondNone: "沒有。規則仍會留著，等有符合的視窗。", "None. The rule stays and waits for one.";
    CondAsText: "改用運算式", "Write an expression";
    CondAsForm: "改用表單", "Use the form";
    CondExpr: "運算式", "Expression";
    CondOdd: "表單放不下這個條件，所以照你寫的顯示。", "The form has no place for this condition, so here it is as you wrote it.";
    CondExprHelp: "可以用 exe、title、focused、dark、hour，以及 &&、||、{0} 和括號。", "Use exe, title, focused, dark and hour, with &&, ||, {0} and parentheses.";
    WrongExe: "要是程式的檔名，例如 zen.exe", "Has to be the file name of a program, such as zen.exe";
    WrongHours: "開始和結束要不一樣", "The beginning and the end have to differ";
    CondInvalid: "這個運算式不能用。", "This expression cannot be used.";
    // Adding a rule.
    AddFromWindow: "從視窗新增…", "From a window…";
    AddRule: "新增規則", "Add rule";
    RuleAdded: "已新增「{0}」", "Added “{0}”";
    AddTitle: "從視窗新增規則", "Add a rule from a window";
    AddPick: "點桌面上的視窗，或在這裡選。Esc 取消。", "Click a window on the desktop, or choose one here. Esc cancels.";
    AddOther: "或從條件開始", "Or begin with a condition";
    AddAgain: "換一個視窗", "Another window";
    AddRules: "已經符合的規則", "Rules it matches already";
    AddNoRules: "沒有。它用的是所有視窗的樣子。", "None. It looks as all windows do.";
    AddFor: "新規則給", "The new rule is for";
    AddProgram: "{0} 的所有視窗", "All windows of {0}";
    AddTitleOnly: "只有標題是「{0}」的", "Only those titled “{0}”";
    AddUntitledNote: "這個視窗沒有標題，所以規則會套用在 {0} 的所有視窗。", "This window has no title, so the rule is for all windows of {0}.";
    AddThis: "加入這條規則", "Add this rule";
    AddWhen: "什麼時候", "When";
    AddAlways: "一直", "Always";
    AddFocus: "有焦點時", "With focus";
    AddNoFocus: "沒有焦點時", "Without focus";
    AtNight: "晚上（21 點到 6 點）", "At night (21:00 to 6:00)";
    AddNoWindows: "現在沒有開著的視窗。", "There are no open windows.";
    AddNoRedrawn: "redrawn 執行後，這裡會列出開著的視窗。", "Once redrawn runs, the open windows are listed here.";
    AddNoList: "連不上 redrawn，所以看不到開著的視窗。", "redrawn cannot be reached, so open windows cannot be listed.";
    Untitled: "沒有標題", "No title";
    Dark: "深色", "Dark";
    Light: "淺色", "Light";
    WindowNth: "第 {0} 個", "#{0}";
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
    Given: "啟動 redrawn 時的參數", "How redrawn was started";
    From: "來自{0}", "From {0}";
    Nth: "第 {0} 條規則", "Rule {0}";
    SameTime: "跟著上面的時間", "Same as the time above";
    Follows: "跟著全部的動畫", "Same as all animations";
    ByStyle: "由樣式決定", "Set by the style";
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
    Pages: "頁面", "Pages";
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
    DrawnHasNone: "自己畫的角沒有方圓程度。", "A corner that you drew has no squareness.";
    EditCorner: "改畫的形狀", "Edit the drawing";
    Radius: "圓角大小", "Corner size";
    Round: "圓形", "Round";
    Squircle: "方圓形", "Squircle";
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
    OwnCorner: "自己畫的角", "Your own corner";
    WhichCorner: "要畫哪個角", "Corner to draw";
    // The large pictures with a line to drag.
    DrawHint: "拖曳這些點來改形狀。在線上按一下可以加點。", "Drag the points to change the shape. Click on the line to add one.";
    AddPoint: "加一個點", "Add a point";
    RemovePoint: "拿掉這個點", "Remove this point";
    SmoothPoint: "這個點要平滑", "Smooth at this point";
    Symmetrical: "兩邊對稱", "Same on both sides";
    Beginning: "起點", "Beginning";
    End: "終點", "End";
    PointOf: "第 {0} 個點，共 {1} 個", "Point {0} of {1}";
    HandleBefore: "第 {0} 個點前面的把手", "Handle before point {0}";
    HandleAfter: "第 {0} 個點後面的把手", "Handle after point {0}";
    AcrossDown: "往右 {0}，往下 {1}", "{0} across, {1} down";
    TimeDone: "時間 {0}，完成 {1}", "time {0}, done {1}";
    Svg: "SVG", "SVG";
    OpenSvg: "開啟 SVG 檔…", "Open SVG file…";
    PasteSvg: "貼上 SVG", "Paste SVG";
    SaveTemplate: "存成 SVG…", "Save as SVG…";
    TemplateSaved: "存好了。可以用繪圖軟體改，再從這裡開啟。", "Saved. Change it in a drawing program, then open it here.";
    TemplateNotSaved: "檔案存不了。", "The file cannot be saved.";
    WhichLine: "檔案裡有好幾條線，要用哪一條？", "There are several lines in it. Which one?";
    LineOf: "第 {0} 條線，共 {1} 條", "Line {0} of {1}";
    FileNotRead: "讀不到這個檔案。", "The file cannot be read.";
    FileTooLarge: "這個檔案太大了，上限是 2 MB。", "The file is too large. The limit is 2 MB.";
    NoPicture: "這不是 SVG 圖。", "This is not an SVG picture.";
    NoLine: "裡面沒有開放的線。封閉的形狀和文字用不上。", "There is no open line in it. Closed shapes and text cannot be used.";
    NoCornerLine: "裡面的線都用不上。要從左邊畫到上邊，而且不和自己交叉。", "None of its lines can be used. One has to go from the left side to the top and not cross itself.";
    NoCurveLine: "裡面的線都用不上。要從左下畫到右上，而且不往左折返。", "None of its lines can be used. One has to go from the lower left to the upper right and never back to the left.";
    CornerHint: "畫左上角：從左邊到上邊的一條線。改好後在 redrawn 的設定面板開啟。", "The upper left corner of a window: one line from its left side to its top. Change it, then open it in the settings panel of redrawn.";
    CurveHint: "動畫的節奏：從左下到右上的一條線。改好後在 redrawn 的設定面板開啟。", "The pace of an animation: one line from the lower left to the upper right. Change it, then open it in the settings panel of redrawn.";
    AsText: "用文字編輯", "As text";
    Four: "四個角分開設定", "Each corner on its own";
    UpperLeft: "左上", "Upper left";
    UpperRight: "右上", "Upper right";
    LowerRight: "右下", "Lower right";
    LowerLeft: "左下", "Lower left";
    Gap: "角比 Windows 的還尖，角落可能露出縫。邊框設 3 可以蓋住。", "This corner is sharper than that of Windows, so there may be a gap. A border of 3 hides it.";
    HideGap: "邊框設 3", "Set border to 3";
    // The page Glass.
    Opacity: "不透明度", "Opacity";
    Solid: "不透明度是 1 時，背景不會透出來。", "With an opacity of 1, nothing shows through.";
    Blur: "背景模糊", "Backdrop blur";
    BlurSaturation: "背景鮮豔度", "Backdrop saturation";
    ShowsThrough: "透出什麼", "What shows through";
    OnlyWallpaper: "只有桌布", "Only the wallpaper";
    WindowsToo: "後面的視窗也透出", "Windows behind, too";
    Cost: "視窗很多時，顯示卡的工作會變成 3 到 7 倍。", "With many windows, this is 3 to 7 times the work for the graphics card.";
    // The page Colour.
    Saturation: "鮮豔度", "Saturation";
    Tint: "色調", "Tint";
    AsTheyAre: "原本的顏色", "As they are";
    Warm: "暖色", "Warm";
    Dim: "變暗", "Dim";
    Invert: "反相", "Invert";
    Grey: "灰階", "Grey";
    OwnAmounts: "自訂紅綠藍", "Own red, green, blue";
    Mixture: "混色表", "Mixture";
    KindOfTint: "自訂的方式", "Kind of tint";
    Amounts: "紅綠藍", "Amounts";
    RedAmount: "紅色留多少", "How much red";
    GreenAmount: "綠色留多少", "How much green";
    BlueAmount: "藍色留多少", "How much blue";
    MixRed: "紅", "Red";
    MixGreen: "綠", "Green";
    MixBlue: "藍", "Blue";
    MixAdd: "加", "Add";
    MixCell: "新的{0}：{1}", "New {0}: {1}";
    MixHint: "每一列是新的紅、綠、藍，由舊的紅、綠、藍各取多少，再加上最後一欄。", "Each row is the new red, green or blue: how much of the old red, green and blue, and what is added.";
    FileInUse: "現在用的是檔案，選一種方式才會換掉它。", "A file is in use. Choose one to replace it.";
    // The page Motion.
    Time: "時間（秒）", "Time in seconds";
    EditCurve: "改這條曲線", "Edit the curve";
    SpringTime: "彈簧自己決定要多久。", "The spring takes the time it needs.";
    Pace: "節奏", "Pace";
    Smooth: "平滑", "Smooth";
    Linear: "等速", "Linear";
    Ease: "緩和", "Ease";
    EaseIn: "慢慢開始", "Ease in";
    EaseOut: "慢慢停下", "Ease out";
    EaseInOut: "慢起慢停", "Ease in and out";
    Overshoot: "衝過頭再回來", "Overshoot";
    Bounce: "彈跳", "Bounce";
    Spring: "彈簧", "Spring";
    OwnCurve: "自訂曲線", "Your own curve";
    OwnCurveChoice: "自訂曲線", "Own curve";
    OwnSpring: "自訂彈簧", "Your own spring";
    Stiffness: "硬度", "Stiffness";
    Damping: "阻尼", "Damping";
    DampingHint: "小於 1 會來回擺動。", "Less than 1 makes it swing.";
    SpringTakes: "彈簧自己決定要多久：{0} 秒", "The spring takes the time it needs: {0} s";
    CurveNotDrawn: "這條曲線不能拖點編輯，會原樣保留。", "This curve cannot be edited by dragging points. It is kept as it is.";
    CurveMixed: "這些視窗用不同的曲線，不能在這裡畫，會原樣保留。", "These windows use different curves, so none can be drawn here. They are kept as they are.";
    CurveFor: "用於「{0}」", "For {0}";
    AllAnimations: "改調全部的動畫", "Edit all animations";
    Open: "開啟", "Open";
    CloseIt: "關閉", "Close";
    Move: "移動", "Move";
    Resize: "改變大小", "Resize";
    Transition: "換外觀", "Change of look";
    TransitionMore: "視窗換到另一條規則時，例如失去焦點。", "When another rule begins to be for a window, such as when it loses the focus.";
    SizeStart: "開始的大小", "Size at first";
    SizeEnd: "結束的大小", "Size at the end";
    OffsetX: "左右位移", "Offset across";
    OffsetY: "上下位移", "Offset down";
    OpacityStart: "開始的不透明度", "Opacity at first";
    OpacityEnd: "結束的不透明度", "Opacity at the end";
    Snapshot: "留著舊畫面", "Keep old picture";
    SnapshotHint: "新畫面好了才淡出。", "It fades once there is a new one.";
    TransitionIn: "規則開始時（秒）", "When the rule begins (s)";
    TransitionOut: "規則結束時（秒）", "When the rule ends (s)";
    SingleTimes: "個別設定的時間", "Times of single settings";
    SingleHint: "0 是立刻變。", "0 changes at once.";
    AddSingle: "加一項", "Add one";
    SingleTime: "{0}的時間（秒，0 是立刻）", "Time of {0} (s, 0 is at once)";
    RemoveSingle: "拿掉{0}的時間", "Remove the time of {0}";
    Zoom: "縮放", "Zoom";
    Fade: "淡入淡出", "Fade";
    SlideIn: "從下方滑入", "Slide from below";
    SlideDown: "往下方滑出", "Slide down";
    Glide: "滑過去", "Glide";
    Crop: "裁切", "Crop";
    Stretch: "拉伸", "Stretch";
    NoAnimation: "沒有動畫", "None";
    Gradually: "慢慢變", "Fade";
    AtOnce: "立刻變", "At once";
    Play: "播放「{0}」", "Play “{0}”";
    NoPlay: "沒有符合的視窗可以示範。", "There is no window to show it on.";
    NoSuchAnimation: "這裡的視窗沒有這個動畫。", "None of these windows has this animation.";
    NotPlayed: "redrawn 現在沒辦法播放。可能有全螢幕程式在前面，或它是用 --no-motion 啟動的。", "redrawn cannot play it now. A full-screen program may be in front, or it was started with --no-motion.";
    // The settings of the panel itself.
    Settings: "設定", "Settings";
    Language: "語言", "Language";
    SystemLanguage: "系統預設", "System default";
    English: "English", "English";
    TraditionalChinese: "繁體中文", "繁體中文";
    WithWindows: "開機時啟動", "Start with Windows";
    Elsewhere: "現在啟動的是另一個資料夾裡的 redrawn。", "A redrawn in another folder is started now.";
    StartThisOne: "改成這一個", "Start this one";
    OffInWindows: "Windows 設定裡的「啟動應用程式」把它關掉了，要在那裡打開。", "It is switched off under Startup apps in the settings of Windows. Switch it on there.";
    NotChanged: "改不了：{0}", "It cannot be changed: {0}";
    PanelNotSaved: "panel.toml 存不了，這項設定只到面板關掉為止。", "panel.toml cannot be saved, so this lasts only until the panel is closed.";
    // Mistakes in fields. The last sentence says what still counts.
    NotInRange: "要是 {0} 到 {1} 的數字。現在仍是 {2}。", "Has to be a number from {0} to {1}. It is still {2}.";
    NoCorner: "要是從左邊畫到上邊的路徑，例如 M0,1 C0,0.3 0.3,0 1,0", "Has to be a path from the left side to the top, such as M0,1 C0,0.3 0.3,0 1,0";
    NoCurve: "要是從左下畫到右上、不往左折返的路徑，例如 M0,1 C0.3,1 0,0 1,0", "Has to be a path from the lower left to the upper right that never goes back to the left, such as M0,1 C0.3,1 0,0 1,0";
    TooManyCurves: "路徑太長了，曲線要少於 20 段", "The path is too long. It may have less than 20 curves.";
    NotOneLine: "要是一條開放的線，不能有 Z，也只能有一個 M", "Has to be one open line, without Z and with only one M";
    CrossesItself: "這條線不能和自己交叉", "The line must not cross itself";
    NoColour: "要像 #ff8000 或 #ff800080", "Has to be like #ff8000 or #ff800080";
    // HLSL files.
    FromFile: "從檔案選…", "From a file…";
    StartFromExample: "從範例開始", "Start from an example";
    OpenInEditor: "在編輯器開啟", "Open in editor";
    ChooseAnother: "換一個檔案…", "Choose another…";
    NotHlsl: "檔案要以 .hlsl 結尾。", "The file has to end in .hlsl.";
    FileNotFound: "找不到這個檔案。", "This file cannot be found.";
    FileMissing: "找不到檔案「{0}」。", "“{0}” cannot be found.";
    FileNotUsed: "這個檔案用不上。", "This file cannot be used.";
    ExampleNotSaved: "範例檔存不了。", "The example file cannot be saved.";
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
    match Language::System.is_chinese(name) {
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
            let has_none = |c| !('\u{3000}'..'\u{a000}').contains(&c);
            // A language is named in itself.
            assert!(english.chars().all(has_none) || *english == "繁體中文");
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

    #[test]
    fn draw_hint_calls_them_points() {
        assert_eq!(
            W::DrawHint.in_tongue(Tongue::Chinese),
            "拖曳這些點來改形狀。在線上按一下可以加點。"
        );
        let english = W::DrawHint.in_tongue(Tongue::English);
        assert!(
            english.contains("points") && !english.contains("dots"),
            "{english}"
        );
    }
}
