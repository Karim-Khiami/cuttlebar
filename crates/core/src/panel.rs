//! Panels above the bar: the right-click menu, and questions such as the one after a
//! switch from the other shell.

use crate::app::APP_NAME;
use crate::apps::App;
use crate::bar::{Area, glass};
use crate::color::Palette;
use crate::frame::{Align, Content, Measure, Node, NodeId};
use crate::layout::DipRect;
use crate::search::Entry;
use crate::switch::other;
use crate::update::Version;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Focus(isize),
    /// A file that the app opened recently.
    OpenFile(String),
    /// Starts the app, also when it is open already.
    Start(u64),
    /// A window of a browser that keeps no history.
    Private(u64),
    /// The same as administrator. Windows asks for permission.
    Admin(u64),
    /// Something in Start.
    Open(Entry),
    OpenAdmin(Entry),
    /// Opens the folder of this file, with the file selected.
    Show(String),
    /// The window of Windows with everything about this file.
    Properties(String),
    Pin(u64),
    /// Always open the profile that the browser has open now.
    KeepProfile(u64),
    Unpin(u64),
    /// Shows what is in a folder on the bar.
    OpenFolder(u64),
    RenameFolder(u64),
    /// Puts the app into a folder of its own.
    NewFolder(u64),
    /// Puts the app into this folder.
    MoveTo(u64, u64),
    TakeOut(u64),
    /// Takes all apps out of a folder, and the folder goes away.
    Unfold(u64),
    /// Keeps an app of Start on the bar, or removes it.
    PinEntry(Entry),
    /// These are about one window.
    Minimize(isize),
    Maximize(isize),
    Restore(isize),
    CloseWindow(isize),
    /// Asks all windows of the app to close.
    Close(u64),
    /// Ends the app's processes. Asks once more.
    End(u64),
    /// All windows at once.
    Overview,
    Clips,
    OpenSettings,
    Update,
    GoBack,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Title(String),
    Item(String, Action),
    Divider,
}

/// A file from Windows' list of recent files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentFile {
    pub name: String,
    pub path: String,
}

const MOST_WINDOWS: usize = 8;
const MOST_FILES: usize = 6;
const MOST_FOLDERS: usize = 4;
/// Both together, so that the menu fits on a small screen.
const MOST_LINES: usize = 10;

fn item(text: &str, action: Action) -> Row {
    Row::Item(text.into(), action)
}

/// What Windows offers for a program.
fn file_rows(admin: Option<Action>, file: Option<&str>) -> Vec<Row> {
    let mut rows = Vec::new();
    rows.extend(admin.map(|action| item("Run as administrator", action)));
    if let Some(file) = file {
        rows.push(item("Open file location", Action::Show(file.into())));
        rows.push(item("Properties", Action::Properties(file.into())));
    }
    rows
}

/// What the menu of an app depends on, besides the app.
#[derive(Debug, Clone, Default)]
pub struct Around<'a> {
    pub recent: &'a [RecentFile],
    /// "End" was clicked once already.
    pub sure: bool,
    /// Windows can run this app as administrator.
    pub admin: bool,
    /// The folders on the bar. `None` leaves out everything about them.
    pub folders: Option<Vec<(u64, &'a str)>>,
}

/// For a folder on the bar.
pub fn folder_menu(folder: &App) -> Vec<Row> {
    vec![
        Row::Title(folder.name.clone()),
        item("Open", Action::OpenFolder(folder.id)),
        item("Rename", Action::RenameFolder(folder.id)),
        item("Take the apps out", Action::Unfold(folder.id)),
    ]
}

/// Into a folder, or out of one.
fn folder_rows(app: &App, folders: &[(u64, &str)]) -> Vec<Row> {
    if app.folder.is_some() {
        return vec![item("Take out of the folder", Action::TakeOut(app.id))];
    }
    let known = folders.iter().take(MOST_FOLDERS);
    let mut rows: Vec<_> = known
        .map(|(folder, name)| Row::Item(format!("Move to {name}"), Action::MoveTo(app.id, *folder)))
        .collect();
    rows.push(item("Move to a new folder", Action::NewFolder(app.id)));
    rows
}

pub fn app_menu(app: &App, around: &Around) -> Vec<Row> {
    let Around { recent, sure, admin, folders } = around;
    let mut rows = vec![Row::Title(app.name.clone())];
    for window in app.windows.iter().take(MOST_WINDOWS) {
        let title = if window.title.is_empty() { &app.name } else { &window.title };
        rows.push(Row::Item(title.clone(), Action::Focus(window.handle)));
    }
    if !recent.is_empty() {
        rows.push(Row::Divider);
        rows.push(Row::Title("Recent".into()));
        let room = MOST_LINES - app.windows.len().min(MOST_WINDOWS);
        for file in recent.iter().take(MOST_FILES.min(room)) {
            rows.push(Row::Item(file.name.clone(), Action::OpenFile(file.path.clone())));
        }
    }
    rows.push(Row::Divider);
    if app.target().is_some() {
        let text = if app.windows.is_empty() { "Open" } else { "New window" };
        rows.push(Row::Item(text.into(), Action::Start(app.id)));
        if app.private_window().is_some() {
            rows.push(item("New private window", Action::Private(app.id)));
        }
        rows.extend(file_rows(admin.then_some(Action::Admin(app.id)), app.program()));
        if app.pin_with_profile().is_some() {
            rows.push(item("Always open this profile", Action::KeepProfile(app.id)));
        }
        rows.push(match app.pin {
            Some(_) => Row::Item("Remove from the bar".into(), Action::Unpin(app.id)),
            None => Row::Item("Keep on the bar".into(), Action::Pin(app.id)),
        });
        if let (Some(folders), true) = (folders, app.pin.is_some()) {
            rows.extend(folder_rows(app, folders));
        }
    }
    match app.windows.len() {
        0 => {}
        1 => rows.push(Row::Item("Close".into(), Action::Close(app.id))),
        n => rows.push(Row::Item(format!("Close all {n} windows"), Action::Close(app.id))),
    }
    // A program of Windows may do more than show this window. Explorer is also
    // the desktop, for example.
    let of_windows = |exe: &str| exe.to_lowercase().contains(r":\windows\");
    if !app.windows.is_empty() && !app.windows.iter().any(|w| of_windows(&w.exe)) {
        let text = if *sure { "End it, unsaved work is lost" } else { "End app" };
        rows.push(Row::Item(text.into(), Action::End(app.id)));
    }
    rows
}

/// For an app, a file or a folder in Start.
pub fn entry_menu(entry: &Entry, pinned: bool) -> Vec<Row> {
    use crate::search::Kind;
    let mut rows = vec![Row::Title(entry.name.clone()), item("Open", Action::Open(entry.clone()))];
    let admin = entry.admin.then(|| Action::OpenAdmin(entry.clone()));
    rows.extend(file_rows(admin, entry.file_path()));
    if entry.kind == Kind::App {
        let text = if pinned { "Remove from the bar" } else { "Keep on the bar" };
        rows.push(item(text, Action::PinEntry(entry.clone())));
    }
    rows
}

/// For the window in front, on the strip at the top.
pub fn window_menu(app: &App, window: isize, maximized: bool, sure: bool, admin: bool) -> Vec<Row> {
    let size = match maximized {
        true => Row::Item("Smaller window".into(), Action::Restore(window)),
        false => Row::Item("Maximize".into(), Action::Maximize(window)),
    };
    // Its name is on the strip already, right above.
    let mut rows = vec![
        Row::Item("Minimize".into(), Action::Minimize(window)),
        size,
        Row::Item("Close".into(), Action::CloseWindow(window)),
    ];
    // The rest is the same as on the app's icon.
    let around = Around { sure, admin, ..Around::default() };
    let more = app_menu(app, &around).into_iter().skip_while(|row| *row != Row::Divider);
    let only_one = app.windows.len() == 1;
    rows.extend(more.filter(|r| !(only_one && matches!(r, Row::Item(_, Action::Close(_))))));
    rows
}

pub fn bar_menu(can_undo: bool, clips: bool, new: Option<Version>) -> Vec<Row> {
    let mut rows = vec![
        Row::Title(APP_NAME.into()),
        Row::Item("Show all windows".into(), Action::Overview),
        Row::Item("Settings".into(), Action::OpenSettings),
    ];
    if clips {
        rows.insert(2, Row::Item("Clipboard history".into(), Action::Clips));
    }
    if let Some(version) = new {
        rows.push(Row::Item(format!("Update to {version}"), Action::Update));
    }
    if can_undo {
        rows.push(Row::Item(format!("Go back to {}", other::NAME), Action::GoBack));
    }
    rows.push(Row::Divider);
    rows.push(Row::Item(format!("Quit {APP_NAME}"), Action::Quit));
    rows
}

const TEXT: f32 = 13.0;
const ROW: f32 = 34.0;
const DIVIDER: f32 = 9.0;
const PADDING: f32 = 6.0;
const RADIUS: f32 = 16.0;

/// Where a menu touches the thing that it belongs to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Anchor {
    /// Its lower edge is here.
    Above(f32),
    /// Its upper edge is here.
    Below(f32),
    /// Its corner is at the pointer, at this height. It opens upwards if it
    /// would go below the second number.
    Corner(f32, f32),
}

/// A menu at its place on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub rows: Vec<Row>,
    pub rect: DipRect,
}

impl Menu {
    /// Centered at `middle`. With a corner, that is where its left edge is.
    pub fn place(
        rows: Vec<Row>,
        middle: f32,
        anchor: Anchor,
        area: Area,
        measure: &dyn Measure,
    ) -> Self {
        let widest = rows.iter().map(|row| match row {
            Row::Title(text) => measure.width(text, TEXT - 1.0, true),
            Row::Item(text, _) => measure.width(text, TEXT, false),
            Row::Divider => 0.0,
        });
        let width = (widest.fold(0.0, f32::max) + 40.0).clamp(190.0, 360.0).ceil();
        let height = rows.iter().map(height_of).sum::<f32>() + 2.0 * PADDING;
        let last = (area.right - width - 8.0).max(area.left + 8.0);
        let left = match anchor {
            Anchor::Corner(..) => middle,
            _ => middle - width / 2.0,
        };
        let x = left.clamp(area.left + 8.0, last).round();
        let y = match anchor {
            Anchor::Above(bottom) => (bottom - height).max(8.0),
            Anchor::Below(top) => top,
            Anchor::Corner(y, lowest) if y + height > lowest => (y - height).max(8.0),
            Anchor::Corner(y, _) => y,
        };
        Self { rows, rect: DipRect::new(x, y, width, height) }
    }

    fn places(&self) -> impl Iterator<Item = (&Row, DipRect)> {
        let mut y = self.rect.y + PADDING;
        let (x, width) = (self.rect.x + PADDING, self.rect.width - 2.0 * PADDING);
        self.rows.iter().map(move |row| {
            let place = DipRect::new(x, y, width, height_of(row));
            y += place.height;
            (row, place)
        })
    }

    /// The number of the item at this place.
    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        self.places().position(|(row, r)| matches!(row, Row::Item(..)) && r.contains(x, y))
    }

    /// The next item for the keys. Below the last one comes the first again.
    pub fn next(&self, from: Option<usize>, back: bool) -> Option<usize> {
        let items: Vec<_> =
            (0..self.rows.len()).filter(|row| self.action(*row).is_some()).collect();
        let place = from.and_then(|row| items.iter().position(|item| *item == row));
        let next = match (place, back) {
            (None, false) => 0,
            (None, true) | (Some(0), true) => items.len().checked_sub(1)?,
            (Some(place), true) => place - 1,
            (Some(place), false) => (place + 1) % items.len(),
        };
        items.get(next).copied()
    }

    pub fn action(&self, row: usize) -> Option<&Action> {
        match self.rows.get(row)? {
            Row::Item(_, action) => Some(action),
            _ => None,
        }
    }

    pub fn nodes(&self, palette: &Palette, over: Option<usize>, out: &mut Vec<Node>) {
        let back = Content::Glass(glass(palette, 0.9, RADIUS));
        out.push(Node::new(NodeId::of("menu"), self.rect, back));
        for (index, (row, place)) in self.places().enumerate() {
            let id = NodeId::of(("menu row", index));
            let inner = DipRect::new(place.x + 14.0, place.y, place.width - 28.0, place.height);
            match row {
                Row::Title(text) => {
                    out.push(Node::new(id, inner, line(text, TEXT - 1.0, true, palette.muted)));
                }
                Row::Item(text, _) => {
                    if over == Some(index) {
                        let light = Content::Fill { radius: 10.0, color: palette.lift };
                        out.push(Node::new(NodeId::of(("menu light", index)), place, light));
                    }
                    out.push(Node::new(id, inner, line(text, TEXT, false, palette.text)));
                }
                Row::Divider => {
                    let y = place.y + place.height / 2.0;
                    let thin = Content::Fill { radius: 0.5, color: palette.text.alpha(0.14) };
                    out.push(Node::new(id, DipRect::new(inner.x, y, inner.width, 1.0), thin));
                }
            }
        }
    }
}

fn height_of(row: &Row) -> f32 {
    match row {
        Row::Title(_) => ROW * 0.8,
        Row::Item(..) => ROW,
        Row::Divider => DIVIDER,
    }
}

fn line(text: &str, size: f32, bold: bool, color: crate::color::Color) -> Content {
    Content::Text { text: text.into(), size, bold, align: Align::Left, color }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// Stay after the switch? Without an answer it goes back in so many seconds.
    Keep(u32),
    Update {
        version: Version,
        /// Something is going on that ends with the bar.
        loses: bool,
    },
    /// The update couldn't start.
    Stuck,
}

/// A question above the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prompt {
    question: Question,
    pub rect: DipRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Yes,
    No,
}

impl Prompt {
    pub fn place(question: Question, area: Area, bottom: f32) -> Self {
        let (width, height) = (440.0, 148.0);
        let x = ((area.left + area.right - width) / 2.0).round();
        Self { question, rect: DipRect::new(x, bottom - height, width, height) }
    }

    fn buttons(&self) -> [(Button, DipRect); 2] {
        let button = |x| DipRect::new(self.rect.x + x, self.rect.y + 94.0, 196.0, 36.0);
        [(Button::No, button(20.0)), (Button::Yes, button(224.0))]
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<Button> {
        self.buttons().into_iter().find(|(_, r)| r.contains(x, y)).map(|(b, _)| b)
    }

    /// The title, the text below it, and the words for no and yes.
    fn words(&self) -> [String; 4] {
        match self.question {
            Question::Keep(seconds) => [
                format!("Keep {APP_NAME}?"),
                match seconds {
                    1 => format!("Going back to {} in 1 second.", other::NAME),
                    n => format!("Going back to {} in {n} seconds.", other::NAME),
                },
                format!("Go back to {}", other::NAME),
                format!("Keep {APP_NAME}"),
            ],
            Question::Update { version, loses } => [
                format!("{APP_NAME} {version} is here"),
                match loses {
                    true => "The bar starts again. This ends timers and clears copied texts.",
                    false => "The bar starts again, which takes about two seconds.",
                }
                .into(),
                "Later".into(),
                "Update".into(),
            ],
            Question::Stuck => [
                "The update didn't work".into(),
                "The website has the new version too.".into(),
                "Close".into(),
                "Open the website".into(),
            ],
        }
    }

    pub fn nodes(&self, palette: &Palette, over: Option<Button>, out: &mut Vec<Node>) {
        let r = self.rect;
        let back = Content::Glass(glass(palette, 0.92, 22.0));
        out.push(Node::new(NodeId::of("prompt"), r, back));
        let at = |y, height| DipRect::new(r.x + 20.0, r.y + y, r.width - 40.0, height);
        let [title, text, no, yes] = self.words();
        let title = line(&title, 20.0, true, palette.text);
        out.push(Node::new(NodeId::of("prompt title"), at(16.0, 30.0), title));
        let text = line(&text, 14.0, false, palette.muted);
        out.push(Node::new(NodeId::of("prompt text"), at(50.0, 24.0), text));
        for ((button, place), label) in self.buttons().into_iter().zip([no, yes]) {
            let (mut fill, color) = match button {
                Button::Yes => (palette.accent, palette.on_accent),
                Button::No => (palette.lift, palette.text),
            };
            if over == Some(button) {
                fill = palette.text.alpha(0.18).over(fill).alpha(fill.a.max(0.24));
            }
            let fill = Content::Fill { radius: 18.0, color: fill };
            out.push(Node::new(NodeId::of(("button", button)), place, fill));
            let label =
                Content::Text { text: label, size: 13.0, bold: true, align: Align::Center, color };
            out.push(Node::new(NodeId::of(("button text", button)), place, label));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{Apps, Pin, WindowInfo};
    use crate::frame::Estimate;

    const AREA: Area = Area { left: 0.0, right: 1536.0, top: 0.0, bottom: 960.0, owned: false };

    fn around(recent: &[RecentFile], sure: bool, admin: bool) -> Around<'_> {
        Around { recent, sure, admin, folders: None }
    }

    fn app(pinned: bool, windows: isize) -> App {
        let pin = Pin {
            name: "Web".into(),
            open: "web.lnk".into(),
            exe: Some("c:\\w.exe".into()),
            ..Pin::default()
        };
        let windows = (1..=windows).map(|handle| WindowInfo {
            handle,
            title: format!("Page {handle}"),
            app_id: None,
            relaunch: None,
            exe: "c:\\w.exe".into(),
            minimized: false,
            full: None,
            calling: false,
        });
        let mut apps = Apps::default();
        apps.update(if pinned { std::slice::from_ref(&pin) } else { &[] }, windows.collect());
        apps.list.remove(0)
    }

    fn texts(rows: &[Row]) -> Vec<&str> {
        rows.iter()
            .filter_map(|r| match r {
                Row::Item(text, _) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_menu_fits_the_state_of_the_app() {
        let of_file = ["Run as administrator", "Open file location", "Properties"];
        let mut wanted = vec!["Open"];
        wanted.extend(of_file);
        wanted.push("Remove from the bar");
        assert_eq!(texts(&app_menu(&app(true, 0), &around(&[], false, true))), wanted);
        let mut wanted = vec!["Page 1", "Page 2", "New window"];
        wanted.extend(&of_file[1..]);
        wanted.extend(["Keep on the bar", "Close all 2 windows", "End app"]);
        assert_eq!(texts(&app_menu(&app(false, 2), &around(&[], false, false))), wanted);
        // The program of an app from the Store is nothing to look at.
        let mut store = app(true, 0);
        store.app_id = Some("Shop.App_1!App".into());
        assert_eq!(
            texts(&app_menu(&store, &around(&[], false, false))),
            ["Open", "Remove from the bar"]
        );
        let file = RecentFile { name: "a.txt".into(), path: "c:\\a.txt".into() };
        let files = vec![file; 9];
        let count = |windows| {
            let rows = app_menu(&app(true, windows), &around(&files, false, true));
            texts(&rows).iter().filter(|t| **t == "a.txt").count()
        };
        assert_eq!((count(1), count(6), count(60)), (MOST_FILES, 4, 2));
        assert!(app_menu(&app(false, 60), &around(&[], false, true)).len() < 20);
        // Explorer is the desktop too.
        let mut explorer = app(false, 1);
        explorer.windows[0].exe = r"C:\Windows\explorer.exe".into();
        assert!(!texts(&app_menu(&explorer, &around(&[], false, false))).contains(&"End app"));
    }

    #[test]
    fn an_entry_of_start_has_the_words_that_fit_it() {
        let exe = Some(r"c:\a.exe".to_string());
        let app = Entry::app("A".into(), "a", exe);
        let mut wanted = vec!["Open", "Run as administrator", "Open file location", "Properties"];
        wanted.push("Keep on the bar");
        assert_eq!(texts(&entry_menu(&app, false)), wanted);
        assert!(texts(&entry_menu(&app, true)).contains(&"Remove from the bar"));
        let store = Entry::app("B".into(), "B!App", None);
        assert_eq!(texts(&entry_menu(&store, false)), ["Open", "Keep on the bar"]);
        let file = Entry::file("n.txt".into(), r"c:\n.txt".into(), false);
        assert_eq!(texts(&entry_menu(&file, false)), ["Open", "Open file location", "Properties"]);
    }

    #[test]
    fn a_menu_at_the_pointer_stays_on_the_screen_and_follows_the_keys() {
        let entry = Entry::app("A".into(), "a", Some(r"c:\a.exe".into()));
        for (x, y) in [(5.0, 100.0), (700.0, 400.0), (1530.0, 850.0)] {
            let rows = entry_menu(&entry, false);
            let menu = Menu::place(rows, x, Anchor::Corner(y, 880.0), AREA, &Estimate);
            let r = menu.rect;
            assert!(r.x >= 0.0 && r.x + r.width <= 1536.0, "{x}");
            assert!(r.y >= 0.0 && r.y + r.height <= 880.0, "{y}");
            assert!(r.y == y || r.y + r.height == y, "a corner is at the pointer");
            // The title in row 0 is skipped.
            assert_eq!((menu.next(None, false), menu.next(None, true)), (Some(1), Some(5)));
            assert_eq!((menu.next(Some(5), false), menu.next(Some(1), true)), (Some(1), Some(5)));
            assert_eq!(menu.next(Some(2), false), Some(3));
        }
    }

    #[test]
    fn going_back_is_only_offered_after_a_switch() {
        let offers =
            |can| texts(&bar_menu(can, false, None)).iter().any(|t| t.contains(other::NAME));
        assert!(offers(true) && !offers(false));
    }

    #[test]
    fn rows_answer_where_they_are_drawn_and_stay_on_the_screen() {
        for middle in [0.0, 700.0, 1536.0] {
            let menu = Menu::place(
                app_menu(&app(true, 3), &around(&[], false, true)),
                middle,
                Anchor::Above(880.0),
                AREA,
                &Estimate,
            );
            assert!(menu.rect.x >= 0.0 && menu.rect.x + menu.rect.width <= 1536.0);
            for (index, (row, r)) in menu.places().enumerate() {
                let found = menu.row_at(r.x + 5.0, r.y + r.height / 2.0);
                assert_eq!(found, matches!(row, Row::Item(..)).then_some(index));
                assert_eq!(menu.action(index).is_some(), found.is_some());
            }
        }
    }

    #[test]
    fn prompt_buttons_answer_where_they_are_drawn() {
        let prompt = Prompt::place(Question::Keep(30), AREA, 880.0);
        for (button, r) in prompt.buttons() {
            assert_eq!(prompt.button_at(r.x + 9.0, r.y + 9.0), Some(button));
            assert!(r.x >= prompt.rect.x && r.x + r.width <= prompt.rect.x + prompt.rect.width);
        }
        assert_eq!(prompt.button_at(prompt.rect.x + 1.0, prompt.rect.y + 1.0), None);
        let mut nodes = Vec::new();
        prompt.nodes(&Palette::sample(true), Some(Button::Yes), &mut nodes);
        assert_eq!(nodes.len(), 7);
    }
}
