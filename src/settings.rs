use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, DeleteObject, EndPaint, GetWindowDC, ReleaseDC, SetBkColor,
    SetTextColor, SetWindowRgn, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_SINGLELINE, DT_TOP, DT_VCENTER, DT_WORDBREAK, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    SetWindowTheme, DRAWITEMSTRUCT, EM_SETMARGINS, EM_SETRECTNP, ODS_DISABLED, ODS_FOCUS,
    ODS_SELECTED, ODT_BUTTON, ODT_LISTBOX, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, IsWindowEnabled, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_RETURN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DrawIconEx, GetClientRect, GetDlgCtrlID,
    GetDlgItem, GetParent, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowTextW,
    IsDialogMessageW, IsIconic, IsZoomed, MessageBoxW, MoveWindow, SendMessageW, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, BS_OWNERDRAW, CREATESTRUCTW, DI_NORMAL,
    EC_LEFTMARGIN, EC_RIGHTMARGIN, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GWLP_USERDATA,
    GWLP_WNDPROC, GWL_STYLE, HMENU, IDYES, LBN_DBLCLK, LBN_SELCHANGE, LBS_HASSTRINGS, LBS_NOTIFY,
    LBS_OWNERDRAWFIXED, LB_ADDSTRING, LB_GETCOUNT, LB_GETCURSEL, LB_GETITEMRECT, LB_GETTEXT,
    LB_GETTEXTLEN, LB_ITEMFROMPOINT, LB_RESETCONTENT, LB_SETCURSEL, LB_SETITEMDATA,
    LB_SETITEMHEIGHT, MB_ICONQUESTION, MB_YESNO, MINMAXINFO, MSG, SIZE_MINIMIZED, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, WA_INACTIVE, WINDOWPLACEMENT, WM_ACTIVATE, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY,
    WM_NCPAINT, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_SIZE, WNDPROC, WPF_RESTORETOMAXIMIZED,
    WS_CAPTION, WS_CHILD, WS_EX_APPWINDOW, WS_EX_CONTROLPARENT, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};

use crate::app::{ActionKey, App};
use crate::autostart;
use crate::config::{Config, ModifierAction, ThemeMode, TrayIndicator, UPDATE_REPO};
use crate::dictionary;
use crate::history;
use crate::hotkeys;
use crate::processes;
use crate::snippets;
use crate::theme;
use crate::tray;
use crate::win32;

const CLASS_NAME: &str = "MyKeySwitch.SettingsWindow";
const CLIENT_WIDTH: i32 = 760;
const CLIENT_HEIGHT: i32 = 620;
const MIN_CLIENT_WIDTH: i32 = CLIENT_WIDTH;
const MIN_CLIENT_HEIGHT: i32 = CLIENT_HEIGHT;
const MAX_CLIENT_WIDTH: i32 = 7680;
const MAX_CLIENT_HEIGHT: i32 = 4320;

const PAGE_LAYOUTS: u8 = 0;
const PAGE_AUTOCORRECT: u8 = 1;
const PAGE_EXCEPTIONS: u8 = 2;
const PAGE_MORE: u8 = 3;
const PAGE_DATA: u8 = 4;
const PAGE_GUIDE: u8 = 5;

const TAB_COUNT: usize = 6;
const TAB_TOP: i32 = 12;
const TAB_HEIGHT: i32 = 40;
const TAB_GAP: i32 = 8;
const TAB_SEPARATOR_TOP: i32 = 56;
const GUIDE_CARD_TOP: i32 = 176;
const GUIDE_CARD_HEIGHT: i32 = 150;
const GUIDE_CARD_GAP: i32 = 10;
const GUIDE_BULLET_TOP: i32 = 36;
const GUIDE_BULLET_STEP: i32 = 34;

const DATA_HISTORY: u8 = 0;
const DATA_RULES: u8 = 1;
const DATA_WORDS: u8 = 2;
const DATA_SNIPPETS: u8 = 3;
const DATA_HISTORY_VISIBLE_LIMIT: usize = 500;

const LIST_ID: i32 = 200;
const LIST_PROCESSES: i32 = 201;
const LIST_DATA: i32 = 202;
const BTN_ASSIGN: i32 = 100;
const BTN_RESET: i32 = 101;
const BTN_REFRESH: i32 = 102;
const CHK_AUTOSTART: i32 = 103;
const CHK_AUTOCORRECT: i32 = 104;

const TAB_LAYOUTS: i32 = 110;
const TAB_AUTOCORRECT: i32 = 111;
const TAB_MORE: i32 = 112;
const TAB_EXCEPTIONS: i32 = 113;
const TAB_DATA: i32 = 114;
const TAB_GUIDE: i32 = 115;

const CHK_EARLY: i32 = 120;
const CHK_TYPOS: i32 = 121;
const CHK_DOUBLE_CAPS: i32 = 122;
const CHK_TELEGRAM: i32 = 123;
const CHK_DOUBLE_SHIFT: i32 = 124;
const CHK_BOTH_SHIFT: i32 = 125;
const CHK_NOTIFY: i32 = 126;
const CHK_SOUND: i32 = 127;
const CHK_HISTORY: i32 = 128;
const EDIT_PAUSE: i32 = 129;
const EDIT_UNDO: i32 = 130;
const BTN_SINGLE_SHIFT: i32 = 131;
const BTN_SINGLE_CTRL: i32 = 132;
const BTN_MANUAL_KEY: i32 = 133;
const BTN_UNDO_KEY: i32 = 134;
const BTN_SUSPEND_KEY: i32 = 135;
const BTN_SEL_LAYOUT_KEY: i32 = 136;
const BTN_SEL_CASE_KEY: i32 = 137;
const BTN_SEL_TRANSLIT_KEY: i32 = 138;
const EDIT_EXCEPTION_WORDS: i32 = 139;
const BTN_CLEAR_HISTORY: i32 = 141;
const BTN_CLEAR_RULES: i32 = 142;
const CHK_CONTEXT: i32 = 143;

const BTN_THEME: i32 = 150;
const BTN_TRAY: i32 = 151;
const CHK_UPDATES: i32 = 152;
const CHK_INSTALL_ON_EXIT: i32 = 153;
const BTN_OPEN_DATA: i32 = 155;
const BTN_OPEN_CONFIG: i32 = 156;
const BTN_CHECK_UPDATES: i32 = 157;
const BTN_ADD_PROCESS: i32 = 158;
const BTN_REFRESH_PROCESSES: i32 = 159;
const BTN_DATA_HISTORY: i32 = 160;
const BTN_DATA_RULES: i32 = 161;
const BTN_DATA_WORDS: i32 = 162;
const BTN_DATA_DELETE: i32 = 163;
const BTN_DATA_ACTION: i32 = 164;
const EDIT_DATA_WORD: i32 = 165;
const BTN_DATA_ADD: i32 = 166;
const EDIT_DATA_SEARCH: i32 = 167;
const EDIT_HISTORY_LIMIT: i32 = 168;
const BTN_HISTORY_LIMIT: i32 = 169;
const BTN_EXPORT_CONFIG: i32 = 170;
const BTN_IMPORT_CONFIG: i32 = 171;
const BTN_RESET_CONFIG: i32 = 172;
const BTN_OPEN_LOG: i32 = 173;
const BTN_COPY_DIAG: i32 = 174;
const BTN_BACKUPS: i32 = 175;
const BTN_DATA_SNIPPETS: i32 = 176;
const EDIT_SNIPPET_TRIGGER: i32 = 177;
const EDIT_SNIPPET_TEXT: i32 = 178;
const BTN_SNIPPET_ADD: i32 = 179;
const CHK_SNIPPET_ENABLED: i32 = 180;
const BTN_SNIPPET_NEW: i32 = 181;
const BTN_OPEN_GUIDE: i32 = 182;
const BTN_OPEN_GUIDE_FOLDER: i32 = 183;

const GUIDE_CARDS: [(&str, [&str; 3]); 4] = [
    (
        "Быстрый старт",
        [
            "На вкладке «Раскладки» назначьте сочетания клавиш для каждой раскладки.",
            "Автокоррекция уже включена; её настройки — на вкладке «Автокоррекция».",
            "Крестик скрывает окно в трей; выход — меню значка в трее → «Выход».",
        ],
    ),
    (
        "Основные клавиши (по умолчанию)",
        [
            "Pause — исправить слово; Pause ×2 — запомнить правило.",
            "Ctrl+Alt+Z — отменить исправление, Ctrl+Alt+P — пауза до перезапуска.",
            "Оба Shift — вкл/выкл автокоррекции; двойной Shift — другая раскладка.",
        ],
    ),
    (
        "Где что искать",
        [
            "«Исключения» — программы, где автокоррекция не нужна.",
            "«Слова и история» — история, правила, свои слова и сниппеты.",
            "«Интерфейс» — тема, трей, обновления, резервные копии и журнал.",
        ],
    ),
    (
        "Если что-то не работает",
        [
            "Проверьте, что автокоррекция включена и не стоит на паузе.",
            "Убедитесь, что программа не в «Исключениях» и это не поле пароля.",
            "Подробные ответы и примеры — в полной инструкции USER_GUIDE.pdf.",
        ],
    ),
];

const BN_CLICKED: u32 = 0;
const EN_CHANGE: u32 = 0x0300;
const EN_KILLFOCUS: u32 = 0x0200;

/// Control currently under the mouse for owner-drawn buttons, tabs and checkboxes.
static HOVER_HWND: AtomicIsize = AtomicIsize::new(0);
/// Window that currently has a pending `TrackMouseEvent(TME_LEAVE)` request.
static TRACKED_HWND: AtomicIsize = AtomicIsize::new(0);
static LAYOUTS_HOVER: AtomicI32 = AtomicI32::new(-1);
static DATA_HOVER: AtomicI32 = AtomicI32::new(-1);
static PROCESS_HOVER: AtomicI32 = AtomicI32::new(-1);
static OLD_PROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();

struct LayoutMetrics {
    margin: i32,
    list_top: i32,
    list_height: i32,
    process_list_top: i32,
    process_list_height: i32,
    button_top: i32,
    button_height: i32,
    assign_width: i32,
    reset_width: i32,
    refresh_width: i32,
    gap: i32,
    checkbox_top: i32,
    checkbox_height: i32,
    checkbox_width: i32,
    exceptions_count_top: i32,
    exceptions_status_top: i32,
    status_top: i32,
    footer_top: i32,
    hint_top: i32,
}

/// Layout metrics for the current client height. The bottom status block stays
/// anchored to the bottom edge, while lists and their action rows use the
/// additional height when the window is made taller. At the minimum height
/// every value matches the original fixed 760x620 layout exactly.
fn metrics(dpi: u32, client_height: i32) -> LayoutMetrics {
    let s = |value: i32| win32::scale(value, dpi);
    let height = client_height.max(s(MIN_CLIENT_HEIGHT));
    let extra = height - s(MIN_CLIENT_HEIGHT);
    LayoutMetrics {
        margin: s(24),
        list_top: s(132),
        list_height: s(194) + extra,
        process_list_top: s(152),
        process_list_height: s(356) + extra,
        button_top: s(336) + extra,
        button_height: s(30),
        assign_width: s(210),
        reset_width: s(110),
        refresh_width: s(150),
        gap: s(10),
        checkbox_top: s(398) + extra,
        checkbox_height: s(24),
        checkbox_width: s(200),
        exceptions_count_top: s(514) + extra,
        exceptions_status_top: s(540) + extra,
        status_top: s(512) + extra,
        footer_top: s(550) + extra,
        hint_top: s(574) + extra,
    }
}

fn settings_style() -> u32 {
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME
}

fn settings_ex_style() -> u32 {
    WS_EX_APPWINDOW | WS_EX_CONTROLPARENT
}

fn minimum_window_size(dpi: u32) -> (i32, i32) {
    unsafe {
        win32::adjust_window_size(
            settings_style(),
            settings_ex_style(),
            dpi,
            win32::scale(MIN_CLIENT_WIDTH, dpi),
            win32::scale(MIN_CLIENT_HEIGHT, dpi),
        )
    }
}

fn saved_logical_client_size(width: Option<i32>, height: Option<i32>) -> (i32, i32) {
    (
        width
            .unwrap_or(CLIENT_WIDTH)
            .clamp(MIN_CLIENT_WIDTH, MAX_CLIENT_WIDTH),
        height
            .unwrap_or(CLIENT_HEIGHT)
            .clamp(MIN_CLIENT_HEIGHT, MAX_CLIENT_HEIGHT),
    )
}

fn px_to_logical(px: i32, dpi: u32) -> i32 {
    let dpi = dpi.max(96) as i64;
    ((px as i64 * 96 + dpi / 2) / dpi) as i32
}

fn window_frame_size(dpi: u32) -> (i32, i32) {
    unsafe { win32::adjust_window_size(settings_style(), settings_ex_style(), dpi, 0, 0) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    id: i32,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

#[cfg(test)]
impl Placement {
    fn right(&self) -> i32 {
        self.left + self.width
    }

    fn bottom(&self) -> i32 {
        self.top + self.height
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.left < other.right()
            && other.left < self.right()
            && self.top < other.bottom()
            && other.top < self.bottom()
    }
}

/// Shared content grid for the settings pages: content width between the side
/// margins plus the three-column and two-column splits with fixed gaps.
struct ContentGrid {
    width: i32,
    right: i32,
    gap: i32,
    col_width: i32,
    half_width: i32,
    x1: i32,
    x2: i32,
    x3: i32,
    second_x: i32,
}

fn content_grid(client_width: i32, margin: i32, dpi: u32) -> ContentGrid {
    let s = |value: i32| win32::scale(value, dpi);
    let width = (client_width - margin * 2).max(s(200));
    let gap = s(10);
    let col_width = ((width - gap * 2) / 3).max(s(150));
    let half_width = (width - gap) / 2;
    let x1 = margin;
    let x2 = x1 + col_width + gap;
    let x3 = x2 + col_width + gap;
    ContentGrid {
        width,
        right: margin + width,
        gap,
        col_width,
        half_width,
        x1,
        x2,
        x3,
        second_x: x1 + half_width + gap,
    }
}

/// Six equal tabs with a fixed gap, sized from the inner content width.
/// The taller bar leaves room for the two-line guide tab label.
fn tab_placements(client_width: i32, margin: i32, dpi: u32) -> [Placement; TAB_COUNT] {
    let s = |value: i32| win32::scale(value, dpi);
    let width = (client_width - margin * 2).max(s(200));
    let gap = s(TAB_GAP);
    let tab_width = ((width - gap * (TAB_COUNT as i32 - 1)) / TAB_COUNT as i32).max(s(96));
    let ids = [
        TAB_LAYOUTS,
        TAB_AUTOCORRECT,
        TAB_EXCEPTIONS,
        TAB_DATA,
        TAB_MORE,
        TAB_GUIDE,
    ];
    let mut tabs = [Placement {
        id: 0,
        left: 0,
        top: 0,
        width: 0,
        height: 0,
    }; TAB_COUNT];
    for (index, id) in ids.into_iter().enumerate() {
        tabs[index] = Placement {
            id,
            left: margin + (tab_width + gap) * index as i32,
            top: s(TAB_TOP),
            width: tab_width,
            height: s(TAB_HEIGHT),
        };
    }
    tabs
}

fn guide_page_placements(grid: &ContentGrid, dpi: u32) -> Vec<Placement> {
    let s = |value: i32| win32::scale(value, dpi);
    vec![
        Placement {
            id: BTN_OPEN_GUIDE,
            left: grid.x1,
            top: s(132),
            width: grid.half_width,
            height: s(32),
        },
        Placement {
            id: BTN_OPEN_GUIDE_FOLDER,
            left: grid.second_x,
            top: s(132),
            width: grid.half_width,
            height: s(32),
        },
    ]
}

/// Four painted reference cards under the guide page buttons.
fn guide_card_rects(grid: &ContentGrid, dpi: u32) -> [RECT; 4] {
    let s = |value: i32| win32::scale(value, dpi);
    let top = s(GUIDE_CARD_TOP);
    let height = s(GUIDE_CARD_HEIGHT);
    let row_step = height + s(GUIDE_CARD_GAP);
    let mut cards = [RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }; 4];
    for (index, card) in cards.iter_mut().enumerate() {
        let row = (index / 2) as i32;
        let column = index % 2;
        let left = if column == 0 { grid.x1 } else { grid.second_x };
        *card = RECT {
            left,
            top: top + row * row_step,
            right: left + grid.half_width,
            bottom: top + row * row_step + height,
        };
    }
    cards
}

fn more_page_placements(grid: &ContentGrid, dpi: u32) -> Vec<Placement> {
    let s = |value: i32| win32::scale(value, dpi);
    let x1 = grid.x1;
    let x2 = grid.second_x;
    let w = grid.half_width;
    vec![
        Placement {
            id: BTN_THEME,
            left: x1,
            top: s(132),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_TRAY,
            left: x2,
            top: s(132),
            width: w,
            height: s(32),
        },
        Placement {
            id: CHK_UPDATES,
            left: x1,
            top: s(174),
            width: w,
            height: s(24),
        },
        Placement {
            id: CHK_INSTALL_ON_EXIT,
            left: x2,
            top: s(174),
            width: w,
            height: s(24),
        },
        Placement {
            id: BTN_CHECK_UPDATES,
            left: x1,
            top: s(208),
            width: grid.col_width,
            height: s(32),
        },
        Placement {
            id: BTN_COPY_DIAG,
            left: grid.x2,
            top: s(208),
            width: grid.col_width,
            height: s(32),
        },
        Placement {
            id: BTN_BACKUPS,
            left: grid.x3,
            top: s(208),
            width: grid.col_width,
            height: s(32),
        },
        Placement {
            id: BTN_EXPORT_CONFIG,
            left: x1,
            top: s(250),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_IMPORT_CONFIG,
            left: x2,
            top: s(250),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_OPEN_DATA,
            left: x1,
            top: s(292),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_OPEN_CONFIG,
            left: x2,
            top: s(292),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_OPEN_LOG,
            left: x1,
            top: s(334),
            width: w,
            height: s(32),
        },
        Placement {
            id: BTN_RESET_CONFIG,
            left: x2,
            top: s(334),
            width: w,
            height: s(32),
        },
    ]
}

fn data_page_placements(grid: &ContentGrid, dpi: u32, mode: u8, status_top: i32) -> Vec<Placement> {
    let s = |value: i32| win32::scale(value, dpi);
    // Keep the original fixed layout at the minimum height and shift only the
    // action row and list bottom when the window grows taller.
    let extra = status_top - s(512);
    let list_bottom = s(446) + extra;
    let action_top = list_bottom + s(8);
    let mode_width = (grid.width - grid.gap * 3) / 4;
    let mode_left = |index: i32| grid.x1 + (mode_width + grid.gap) * index;
    let add_width = s(140);
    let edit_width = (grid.half_width - add_width - grid.gap).max(0);
    let limit_label_width = s(44);
    let limit_edit_width = s(70);
    let apply_width = s(128);
    let filter_gap = s(8);
    let apply_left = grid.right - apply_width;
    let limit_edit_left = apply_left - filter_gap - limit_edit_width;
    let search_label_width = s(46);
    let search_left = grid.x1 + search_label_width + filter_gap;
    let search_width =
        (limit_edit_left - limit_label_width - filter_gap - filter_gap - search_left).max(s(120));
    let snippet_label_width = s(58);
    let snippet_gap = s(8);
    let snippet_field_left = grid.x1 + snippet_label_width + snippet_gap;
    let snippet_trigger_width = s(156);
    let snippet_enabled_left = snippet_field_left + snippet_trigger_width + s(12);
    let snippet_enabled_width = s(142);
    let snippet_new_width = s(96);
    let snippet_add_left = grid.right - add_width;
    let snippet_new_left = snippet_add_left - snippet_gap - snippet_new_width;
    let snippet_text_left = snippet_field_left;
    let snippet_text_width = (grid.right - snippet_text_left).max(s(140));
    let list_top = if mode == DATA_SNIPPETS {
        s(308)
    } else {
        s(208)
    };
    let list_height = (list_bottom - list_top).max(s(100));
    vec![
        Placement {
            id: BTN_DATA_HISTORY,
            left: mode_left(0),
            top: s(132),
            width: mode_width,
            height: s(32),
        },
        Placement {
            id: BTN_DATA_RULES,
            left: mode_left(1),
            top: s(132),
            width: mode_width,
            height: s(32),
        },
        Placement {
            id: BTN_DATA_WORDS,
            left: mode_left(2),
            top: s(132),
            width: mode_width,
            height: s(32),
        },
        Placement {
            id: BTN_DATA_SNIPPETS,
            left: mode_left(3),
            top: s(132),
            width: mode_width,
            height: s(32),
        },
        Placement {
            id: EDIT_DATA_SEARCH,
            left: search_left,
            top: s(174),
            width: search_width,
            height: s(28),
        },
        Placement {
            id: EDIT_HISTORY_LIMIT,
            left: limit_edit_left,
            top: s(174),
            width: limit_edit_width,
            height: s(28),
        },
        Placement {
            id: BTN_HISTORY_LIMIT,
            left: apply_left,
            top: s(174),
            width: apply_width,
            height: s(28),
        },
        Placement {
            id: EDIT_SNIPPET_TRIGGER,
            left: snippet_field_left,
            top: s(172),
            width: snippet_trigger_width,
            height: s(28),
        },
        Placement {
            id: CHK_SNIPPET_ENABLED,
            left: snippet_enabled_left,
            top: s(172),
            width: snippet_enabled_width,
            height: s(28),
        },
        Placement {
            id: BTN_SNIPPET_NEW,
            left: snippet_new_left,
            top: s(172),
            width: snippet_new_width,
            height: s(28),
        },
        Placement {
            id: BTN_SNIPPET_ADD,
            left: snippet_add_left,
            top: s(172),
            width: add_width,
            height: s(28),
        },
        Placement {
            id: EDIT_SNIPPET_TEXT,
            left: snippet_text_left,
            top: s(206),
            width: snippet_text_width,
            height: s(68),
        },
        Placement {
            id: LIST_DATA,
            left: grid.x1 + 1,
            top: list_top,
            width: grid.width - 2,
            height: list_height,
        },
        Placement {
            id: BTN_DATA_ACTION,
            left: grid.x1,
            top: action_top,
            width: grid.half_width,
            height: s(32),
        },
        Placement {
            id: BTN_DATA_DELETE,
            left: grid.second_x,
            top: action_top,
            width: grid.half_width,
            height: s(32),
        },
        Placement {
            id: EDIT_DATA_WORD,
            left: grid.x1,
            top: action_top,
            width: edit_width,
            height: s(32),
        },
        Placement {
            id: BTN_DATA_ADD,
            left: grid.x1 + edit_width + grid.gap,
            top: action_top,
            width: add_width,
            height: s(32),
        },
    ]
}

pub fn create(app: &mut App) -> anyhow::Result<HWND> {
    unsafe {
        win32::register_class(CLASS_NAME, Some(settings_wndproc), theme::window_brush())?;
    }

    let dpi = win32::system_dpi();
    app.ensure_fonts(dpi);
    let style = settings_style();
    let ex_style = settings_ex_style();
    let min_client_width = win32::scale(MIN_CLIENT_WIDTH, dpi);
    let min_client_height = win32::scale(MIN_CLIENT_HEIGHT, dpi);
    let (saved_width, saved_height) = saved_logical_client_size(
        app.config.interface.window_width,
        app.config.interface.window_height,
    );
    let mut client_width = win32::scale(saved_width, dpi).max(min_client_width);
    let mut client_height = win32::scale(saved_height, dpi).max(min_client_height);
    let (mut width, mut height) =
        unsafe { win32::adjust_window_size(style, ex_style, dpi, client_width, client_height) };
    let frame_width = (width - client_width).max(0);
    let frame_height = (height - client_height).max(0);
    let saved_position = match (app.config.interface.window_x, app.config.interface.window_y) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    let work = unsafe {
        match saved_position {
            Some((x, y)) => win32::work_area_for_window(x, y, width, height),
            None => win32::work_area(),
        }
    };
    let (fitted_width, fitted_height) = win32::clamp_client_size_to_work_area(
        client_width,
        client_height,
        min_client_width,
        min_client_height,
        frame_width,
        frame_height,
        &work,
    );
    if fitted_width != client_width || fitted_height != client_height {
        client_width = fitted_width;
        client_height = fitted_height;
        let adjusted =
            unsafe { win32::adjust_window_size(style, ex_style, dpi, client_width, client_height) };
        width = adjusted.0;
        height = adjusted.1;
    }
    let (x, y) = match saved_position {
        Some((x, y)) => unsafe { win32::fit_window_to_nearest_monitor(x, y, width, height) },
        None => {
            let default_x = work.left + ((work.right - work.left) - width) / 2;
            let default_y = work.top + ((work.bottom - work.top) - height) / 2;
            win32::clamp_window_origin(default_x, default_y, width, height, &work)
        }
    };

    let class_name = win32::to_wide(CLASS_NAME);
    let title = win32::to_wide("MyKeySwitch");
    let app_ptr = app as *mut App as *const c_void;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            win32::hinstance(),
            app_ptr,
        )
    };
    if hwnd.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать окно настроек: {}",
            win32::last_error_text()
        ));
    }

    unsafe {
        win32::set_window_icon(hwnd);
        theme::apply_window_theme(hwnd);
        let actual_dpi = win32::dpi_for_window(hwnd);
        app.ensure_fonts(actual_dpi);
    }
    create_controls(hwnd, app)?;
    Ok(hwnd)
}

fn create_controls(hwnd: HWND, app: &mut App) -> anyhow::Result<()> {
    let hinstance = unsafe { win32::hinstance() };
    let list_class = win32::to_wide("LISTBOX");
    let button_class = win32::to_wide("BUTTON");
    let list_style = WS_CHILD
        | WS_VISIBLE
        | WS_VSCROLL
        | WS_TABSTOP
        | (LBS_OWNERDRAWFIXED | LBS_NOTIFY | LBS_HASSTRINGS) as u32;
    let list = unsafe {
        CreateWindowExW(
            0,
            list_class.as_ptr(),
            null(),
            list_style,
            0,
            0,
            100,
            100,
            hwnd,
            LIST_ID as usize as HMENU,
            hinstance,
            null(),
        )
    };
    if list.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать список раскладок: {}",
            win32::last_error_text()
        ));
    }

    apply_control_theme(list);
    unsafe {
        subclass_control(list, list_hover_proc);
    }

    let data_list = unsafe {
        CreateWindowExW(
            0,
            list_class.as_ptr(),
            null(),
            list_style,
            0,
            0,
            100,
            100,
            hwnd,
            LIST_DATA as usize as HMENU,
            hinstance,
            null(),
        )
    };
    if data_list.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать список данных: {}",
            win32::last_error_text()
        ));
    }
    apply_control_theme(data_list);
    unsafe {
        subclass_control(data_list, list_hover_proc);
    }

    let process_style = WS_CHILD
        | WS_VISIBLE
        | WS_VSCROLL
        | WS_TABSTOP
        | (LBS_OWNERDRAWFIXED | LBS_NOTIFY | LBS_HASSTRINGS) as u32;
    let process_list = unsafe {
        CreateWindowExW(
            0,
            list_class.as_ptr(),
            null(),
            process_style,
            0,
            0,
            100,
            100,
            hwnd,
            LIST_PROCESSES as usize as HMENU,
            hinstance,
            null(),
        )
    };
    if process_list.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать список программ: {}",
            win32::last_error_text()
        ));
    }
    unsafe {
        apply_control_theme(process_list);
        subclass_control(process_list, process_list_proc);
    }

    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        BTN_ASSIGN,
        "Назначить сочетание…",
        BS_OWNERDRAW as u32,
    )?;
    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        BTN_RESET,
        "Сбросить",
        BS_OWNERDRAW as u32,
    )?;
    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        BTN_REFRESH,
        "Обновить список",
        BS_OWNERDRAW as u32,
    )?;
    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        CHK_AUTOSTART,
        "Запускать при входе",
        BS_OWNERDRAW as u32,
    )?;
    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        CHK_AUTOCORRECT,
        "Автокоррекция",
        BS_OWNERDRAW as u32,
    )?;

    for (id, text) in [
        (TAB_LAYOUTS, "Раскладки"),
        (TAB_AUTOCORRECT, "Автокоррекция"),
        (TAB_EXCEPTIONS, "Исключения"),
        (TAB_DATA, "Слова и история"),
        (TAB_MORE, "Интерфейс"),
        (TAB_GUIDE, "Инструкция"),
    ] {
        create_button(
            hwnd,
            hinstance,
            button_class.as_ptr(),
            id,
            text,
            BS_OWNERDRAW as u32,
        )?;
    }

    for (id, text) in [
        (CHK_EARLY, "Раннее переключение"),
        (CHK_TYPOS, "Исправлять опечатки"),
        (CHK_DOUBLE_CAPS, "Две заглавные в начале"),
        (CHK_TELEGRAM, "Telegram: \" → @"),
        (CHK_CONTEXT, "Учитывать соседние слова"),
        (CHK_DOUBLE_SHIFT, "Двойной Shift"),
        (CHK_BOTH_SHIFT, "Оба Shift — вкл/выкл"),
        (CHK_NOTIFY, "Уведомления"),
        (CHK_SOUND, "Звук уведомлений"),
        (CHK_HISTORY, "Вести историю"),
    ] {
        create_button(
            hwnd,
            hinstance,
            button_class.as_ptr(),
            id,
            text,
            BS_OWNERDRAW as u32,
        )?;
    }

    for (id, text) in [
        (BTN_SINGLE_SHIFT, "Одиночный Shift"),
        (BTN_SINGLE_CTRL, "Одиночный Ctrl"),
        (BTN_MANUAL_KEY, "Исправить слово"),
        (BTN_UNDO_KEY, "Отменить исправление"),
        (BTN_SUSPEND_KEY, "Пауза автокоррекции"),
        (BTN_SEL_LAYOUT_KEY, "Другая раскладка"),
        (BTN_SEL_CASE_KEY, "Регистр выделенного"),
        (BTN_SEL_TRANSLIT_KEY, "Транслитерация"),
        (BTN_CLEAR_HISTORY, "Очистить историю"),
        (BTN_CLEAR_RULES, "Очистить правила"),
        (BTN_THEME, "Тема"),
        (BTN_TRAY, "Индикатор в трее"),
        (BTN_CHECK_UPDATES, "Проверить обновления"),
        (BTN_OPEN_DATA, "Открыть папку данных"),
        (BTN_OPEN_CONFIG, "Открыть config.json"),
        (BTN_ADD_PROCESS, "Добавить программу…"),
        (BTN_REFRESH_PROCESSES, "Обновить список"),
        (BTN_DATA_HISTORY, "История"),
        (BTN_DATA_RULES, "Правила"),
        (BTN_DATA_WORDS, "Свои слова"),
        (BTN_DATA_SNIPPETS, "Сниппеты"),
        (BTN_DATA_DELETE, "Удалить"),
        (BTN_DATA_ACTION, "В исключения"),
        (BTN_DATA_ADD, "Добавить слово"),
        (BTN_SNIPPET_ADD, "Добавить сниппет"),
        (BTN_SNIPPET_NEW, "Новый"),
        (BTN_EXPORT_CONFIG, "Экспорт config.json"),
        (BTN_IMPORT_CONFIG, "Импорт config.json"),
        (BTN_RESET_CONFIG, "Сбросить настройки"),
        (BTN_OPEN_LOG, "Открыть журнал"),
        (BTN_COPY_DIAG, "Копировать диагностику"),
        (BTN_BACKUPS, "Резервные копии"),
        (BTN_OPEN_GUIDE, "Открыть инструкцию (PDF)"),
        (BTN_OPEN_GUIDE_FOLDER, "Открыть папку с инструкцией"),
    ] {
        create_button(
            hwnd,
            hinstance,
            button_class.as_ptr(),
            id,
            text,
            BS_OWNERDRAW as u32,
        )?;
    }

    for (id, text) in [
        (CHK_UPDATES, "Проверять обновления"),
        (CHK_INSTALL_ON_EXIT, "Ставить при выходе"),
        (CHK_SNIPPET_ENABLED, "Включён"),
    ] {
        create_button(
            hwnd,
            hinstance,
            button_class.as_ptr(),
            id,
            text,
            BS_OWNERDRAW as u32,
        )?;
    }

    create_edit(hwnd, hinstance, EDIT_PAUSE, single_line_edit())?;
    create_edit(hwnd, hinstance, EDIT_UNDO, single_line_edit())?;
    create_edit(
        hwnd,
        hinstance,
        EDIT_EXCEPTION_WORDS,
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | ES_MULTILINE as u32
            | ES_AUTOVSCROLL as u32
            | ES_WANTRETURN as u32,
    )?;
    create_edit(hwnd, hinstance, EDIT_DATA_WORD, single_line_edit())?;
    create_edit(hwnd, hinstance, EDIT_DATA_SEARCH, single_line_edit())?;
    create_edit(hwnd, hinstance, EDIT_HISTORY_LIMIT, single_line_edit())?;
    create_edit(hwnd, hinstance, EDIT_SNIPPET_TRIGGER, single_line_edit())?;
    create_edit(hwnd, hinstance, EDIT_SNIPPET_TEXT, multiline_edit())?;
    create_button(
        hwnd,
        hinstance,
        button_class.as_ptr(),
        BTN_HISTORY_LIMIT,
        "Применить лимит",
        BS_OWNERDRAW as u32,
    )?;

    app.settings_page = page_from_key(&app.config.interface.settings_tab);
    app.settings_data_mode = data_mode_from_key(&app.config.interface.data_mode);
    apply_fonts(hwnd, app);
    layout_controls(hwnd, app);
    refresh_page(app);
    Ok(())
}

fn page_from_key(key: &str) -> u8 {
    match key {
        "autocorrect" => PAGE_AUTOCORRECT,
        "exceptions" => PAGE_EXCEPTIONS,
        "data" => PAGE_DATA,
        "interface" => PAGE_MORE,
        "guide" => PAGE_GUIDE,
        _ => PAGE_LAYOUTS,
    }
}

fn page_key(page: u8) -> &'static str {
    match page {
        PAGE_AUTOCORRECT => "autocorrect",
        PAGE_EXCEPTIONS => "exceptions",
        PAGE_DATA => "data",
        PAGE_MORE => "interface",
        PAGE_GUIDE => "guide",
        _ => "layouts",
    }
}

fn data_mode_from_key(key: &str) -> u8 {
    match key {
        "rules" => DATA_RULES,
        "words" => DATA_WORDS,
        "snippets" => DATA_SNIPPETS,
        _ => DATA_HISTORY,
    }
}

fn data_mode_key(mode: u8) -> &'static str {
    match mode {
        DATA_RULES => "rules",
        DATA_WORDS => "words",
        DATA_SNIPPETS => "snippets",
        _ => "history",
    }
}

fn single_line_edit() -> u32 {
    WS_CHILD | WS_VISIBLE | WS_TABSTOP
}

fn multiline_edit() -> u32 {
    WS_CHILD
        | WS_VISIBLE
        | WS_TABSTOP
        | WS_VSCROLL
        | ES_MULTILINE as u32
        | ES_AUTOVSCROLL as u32
        | ES_WANTRETURN as u32
}

fn apply_control_theme(control: HWND) {
    let theme_name = if theme::is_dark() {
        win32::to_wide("DarkMode_Explorer")
    } else {
        win32::to_wide("")
    };
    unsafe {
        let _ = SetWindowTheme(control, theme_name.as_ptr(), null());
    }
}

fn apply_round_region(control: HWND, width: i32, height: i32, radius: i32) {
    if width <= 0 || height <= 0 {
        return;
    }
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        if region.is_null() {
            return;
        }
        if SetWindowRgn(control, region, 1) == 0 {
            DeleteObject(region as HGDIOBJ);
        }
    }
}

fn is_edit_id(id: i32) -> bool {
    matches!(
        id,
        EDIT_PAUSE
            | EDIT_UNDO
            | EDIT_EXCEPTION_WORDS
            | EDIT_DATA_WORD
            | EDIT_DATA_SEARCH
            | EDIT_HISTORY_LIMIT
            | EDIT_SNIPPET_TRIGGER
            | EDIT_SNIPPET_TEXT
    )
}

/// Gives an EDIT control rounded corners and text padding so it matches the
/// rest of the owner-drawn UI. The frame itself is painted in `paint_edit_frame`.
fn configure_edit(control: HWND) {
    unsafe {
        let dpi = win32::dpi_for_window(control);
        let s = |value: i32| win32::scale(value, dpi);
        let mut window: RECT = std::mem::zeroed();
        GetWindowRect(control, &mut window);
        apply_round_region(
            control,
            window.right - window.left,
            window.bottom - window.top,
            s(16),
        );
        let pad_x = s(10);
        let margins = ((pad_x as isize) << 16) | pad_x as isize;
        SendMessageW(
            control,
            EM_SETMARGINS,
            (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
            margins,
        );
        let style = GetWindowLongPtrW(control, GWL_STYLE);
        if style & ES_MULTILINE as isize != 0 {
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(control, &mut client);
            let pad_y = s(6);
            let mut format = RECT {
                left: client.left + pad_x,
                top: client.top + pad_y,
                right: (client.right - pad_x).max(client.left + pad_x + 1),
                bottom: (client.bottom - pad_y).max(client.top + pad_y + 1),
            };
            SendMessageW(control, EM_SETRECTNP, 0, &mut format as *mut RECT as isize);
        }
    }
}

unsafe fn paint_edit_frame(hwnd: HWND) {
    let hdc = GetWindowDC(hwnd);
    if hdc.is_null() {
        return;
    }
    let mut window: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut window);
    let width = window.right - window.left;
    let height = window.bottom - window.top;
    if width > 0 && height > 0 {
        let dpi = win32::dpi_for_window(hwnd);
        let radius = win32::scale(16, dpi);
        let enabled = IsWindowEnabled(hwnd) != 0;
        let focused = enabled && GetFocus() == hwnd && GetActiveWindow() == GetParent(hwnd);
        let hovered = enabled && is_hovered(hwnd);
        let border = if focused {
            theme::accent()
        } else if !enabled {
            theme::border_soft()
        } else if hovered {
            theme::border_strong()
        } else {
            theme::border()
        };
        let frame = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        theme::round_outline(hdc, &frame, radius, border);
        if focused {
            let inner = RECT {
                left: 1,
                top: 1,
                right: width - 1,
                bottom: height - 1,
            };
            theme::round_outline(hdc, &inner, (radius - 2).max(4), border);
        }
    }
    ReleaseDC(hwnd, hdc);
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            if !is_hovered(hwnd) {
                HOVER_HWND.store(hwnd as isize, Ordering::Relaxed);
                win32::invalidate(hwnd);
            }
        }
        WM_MOUSELEAVE => {
            untrack_leave(hwnd);
            if is_hovered(hwnd) {
                HOVER_HWND.store(0, Ordering::Relaxed);
            }
            win32::invalidate(hwnd);
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let result = forward_control_proc(hwnd, message, wparam, lparam);
            win32::invalidate(hwnd);
            return result;
        }
        WM_PAINT => {
            let result = forward_control_proc(hwnd, message, wparam, lparam);
            paint_edit_frame(hwnd);
            return result;
        }
        WM_NCPAINT => {
            let result = forward_control_proc(hwnd, message, wparam, lparam);
            paint_edit_frame(hwnd);
            return result;
        }
        WM_SIZE => {
            let result = forward_control_proc(hwnd, message, wparam, lparam);
            configure_edit(hwnd);
            win32::invalidate(hwnd);
            return result;
        }
        WM_NCDESTROY => {
            untrack_leave(hwnd);
            clear_window_hover(hwnd);
            let old = original_proc(hwnd);
            forget_subclass(hwnd);
            return match old {
                Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
                None => DefWindowProcW(hwnd, message, wparam, lparam),
            };
        }
        _ => {}
    }
    forward_control_proc(hwnd, message, wparam, lparam)
}

unsafe fn forward_control_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match original_proc(hwnd) {
        Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
        None => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn old_procs() -> &'static Mutex<HashMap<isize, isize>> {
    OLD_PROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn original_proc(hwnd: HWND) -> WNDPROC {
    let old = old_procs()
        .lock()
        .ok()
        .and_then(|map| map.get(&(hwnd as isize)).copied());
    old.map(|proc| unsafe { std::mem::transmute::<isize, WNDPROC>(proc) })
        .unwrap_or(None)
}

unsafe fn subclass_control(
    hwnd: HWND,
    proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) {
    let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as usize as isize);
    if old != 0 {
        if let Ok(mut map) = old_procs().lock() {
            map.insert(hwnd as isize, old);
        }
    }
}

fn forget_subclass(hwnd: HWND) {
    if let Ok(mut map) = old_procs().lock() {
        map.remove(&(hwnd as isize));
    }
}

fn is_hovered(hwnd: HWND) -> bool {
    HOVER_HWND.load(Ordering::Relaxed) == hwnd as isize
}

fn clear_window_hover(hwnd: HWND) {
    if is_hovered(hwnd) {
        HOVER_HWND.store(0, Ordering::Relaxed);
    }
}

fn track_leave(hwnd: HWND) {
    if TRACKED_HWND.load(Ordering::Relaxed) == hwnd as isize {
        return;
    }
    let mut event = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    if unsafe { TrackMouseEvent(&mut event) } != 0 {
        TRACKED_HWND.store(hwnd as isize, Ordering::Relaxed);
    }
}

fn untrack_leave(hwnd: HWND) {
    if TRACKED_HWND.load(Ordering::Relaxed) == hwnd as isize {
        TRACKED_HWND.store(0, Ordering::Relaxed);
    }
}

fn hover_slot(id: i32) -> Option<&'static AtomicI32> {
    match id {
        LIST_ID => Some(&LAYOUTS_HOVER),
        LIST_DATA => Some(&DATA_HOVER),
        LIST_PROCESSES => Some(&PROCESS_HOVER),
        _ => None,
    }
}

fn list_hover_index(id: i32) -> i32 {
    hover_slot(id)
        .map(|slot| slot.load(Ordering::Relaxed))
        .unwrap_or(-1)
}

fn set_list_hover(hwnd: HWND, index: i32) {
    let id = unsafe { GetDlgCtrlID(hwnd) };
    let Some(slot) = hover_slot(id) else {
        return;
    };
    if slot.swap(index, Ordering::Relaxed) != index {
        unsafe {
            win32::invalidate(hwnd);
        }
    }
}

fn update_list_hover(hwnd: HWND, lparam: LPARAM) {
    track_leave(hwnd);
    let result = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, lparam)
    };
    let outside = (result >> 16) & 1;
    let index = if outside != 0 {
        -1
    } else {
        (result & 0xFFFF) as i32
    };
    set_list_hover(hwnd, index);
}

/// Paints a friendly placeholder inside an owner-drawn list when it has no rows.
/// Returns false when the list has items and the default paint must run.
unsafe fn paint_empty_list(hwnd: HWND) -> bool {
    let count = windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_GETCOUNT, 0, 0);
    if count != 0 {
        return false;
    }
    let id = GetDlgCtrlID(hwnd);
    let parent = GetParent(hwnd);
    let app_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA) as *const App;
    if app_ptr.is_null() {
        return false;
    }
    let app = &*app_ptr;
    let (title, subtitle) = match id {
        LIST_ID => ("Раскладки Windows не найдены", "Нажмите «Обновить список»"),
        LIST_PROCESSES => ("Нет доступных программ", "Нажмите «Обновить список»"),
        LIST_DATA => match app.settings_data_mode {
            DATA_HISTORY => {
                if app.history_query.trim().is_empty() {
                    (
                        "История исправлений пуста",
                        "Исправленные слова появятся здесь",
                    )
                } else {
                    ("Ничего не найдено", "Попробуйте изменить запрос")
                }
            }
            DATA_RULES => (
                "Правил пока нет",
                "Нажмите Pause дважды на слове, чтобы запомнить правило",
            ),
            DATA_WORDS => ("Своих слов пока нет", "Добавьте слово в поле ниже"),
            _ => (
                "Сниппетов пока нет",
                "Заполните триггер и текст замены, затем нажмите «Добавить сниппет»",
            ),
        },
        _ => return false,
    };
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let background = if id == LIST_PROCESSES {
        theme::window_bg()
    } else {
        theme::surface()
    };
    theme::fill(hdc, &client, background);
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let middle = (client.top + client.bottom) / 2;
    let title_rect = RECT {
        left: client.left + s(16),
        top: middle - s(28),
        right: client.right - s(16),
        bottom: middle - s(2),
    };
    let subtitle_rect = RECT {
        left: client.left + s(16),
        top: middle + s(2),
        right: client.right - s(16),
        bottom: middle + s(26),
    };
    win32::draw_text(
        hdc,
        title,
        title_rect,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        app.bold_font,
        theme::text_muted(),
    );
    win32::draw_text(
        hdc,
        subtitle,
        subtitle_rect,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        app.small_font,
        theme::text_dim(),
    );
    EndPaint(hwnd, &ps);
    true
}

unsafe extern "system" fn button_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            if !is_hovered(hwnd) {
                HOVER_HWND.store(hwnd as isize, Ordering::Relaxed);
                win32::invalidate(hwnd);
            }
        }
        WM_MOUSELEAVE => {
            untrack_leave(hwnd);
            if is_hovered(hwnd) {
                HOVER_HWND.store(0, Ordering::Relaxed);
            }
            win32::invalidate(hwnd);
        }
        WM_NCDESTROY => {
            untrack_leave(hwnd);
            clear_window_hover(hwnd);
            let old = original_proc(hwnd);
            forget_subclass(hwnd);
            return match old {
                Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
                None => DefWindowProcW(hwnd, message, wparam, lparam),
            };
        }
        _ => {}
    }
    match original_proc(hwnd) {
        Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
        None => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe extern "system" fn list_hover_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEMOVE => update_list_hover(hwnd, lparam),
        WM_MOUSELEAVE => {
            untrack_leave(hwnd);
            set_list_hover(hwnd, -1);
        }
        WM_PAINT if paint_empty_list(hwnd) => return 0,
        WM_NCDESTROY => {
            untrack_leave(hwnd);
            set_list_hover(hwnd, -1);
            let old = original_proc(hwnd);
            forget_subclass(hwnd);
            return match old {
                Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
                None => DefWindowProcW(hwnd, message, wparam, lparam),
            };
        }
        _ => {}
    }
    match original_proc(hwnd) {
        Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
        None => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Reapply the current theme to native children that draw their own
/// scrollbars (lists and multiline edits).
pub fn apply_control_themes(app: &App) {
    if app.settings.is_null() {
        return;
    }
    for id in [
        LIST_ID,
        LIST_PROCESSES,
        LIST_DATA,
        EDIT_PAUSE,
        EDIT_UNDO,
        EDIT_EXCEPTION_WORDS,
        EDIT_DATA_WORD,
        EDIT_DATA_SEARCH,
        EDIT_HISTORY_LIMIT,
        EDIT_SNIPPET_TRIGGER,
        EDIT_SNIPPET_TEXT,
    ] {
        let control = unsafe { GetDlgItem(app.settings, id) };
        if !control.is_null() {
            apply_control_theme(control);
            unsafe {
                win32::invalidate(control);
            }
        }
    }
}

fn create_edit(
    parent: HWND,
    hinstance: windows_sys::Win32::Foundation::HINSTANCE,
    id: i32,
    style: u32,
) -> anyhow::Result<()> {
    let edit_class = win32::to_wide("EDIT");
    let control = unsafe {
        CreateWindowExW(
            0,
            edit_class.as_ptr(),
            null(),
            style,
            0,
            0,
            100,
            24,
            parent,
            id as usize as HMENU,
            hinstance,
            null(),
        )
    };
    if control.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать поле ввода: {}",
            win32::last_error_text()
        ));
    }
    apply_control_theme(control);
    unsafe {
        subclass_control(control, edit_subclass_proc);
    }
    configure_edit(control);
    Ok(())
}

fn create_button(
    parent: HWND,
    hinstance: windows_sys::Win32::Foundation::HINSTANCE,
    class: windows_sys::core::PCWSTR,
    id: i32,
    text: &str,
    style: u32,
) -> anyhow::Result<()> {
    let text = win32::to_wide(text);
    let control = unsafe {
        CreateWindowExW(
            0,
            class,
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            0,
            0,
            100,
            30,
            parent,
            id as usize as HMENU,
            hinstance,
            null(),
        )
    };
    if control.is_null() {
        return Err(anyhow::anyhow!(
            "не удалось создать элемент управления: {}",
            win32::last_error_text()
        ));
    }
    unsafe {
        subclass_control(control, button_subclass_proc);
    }
    Ok(())
}

fn apply_fonts(hwnd: HWND, app: &App) {
    let ids = [
        LIST_ID,
        LIST_PROCESSES,
        LIST_DATA,
        BTN_ASSIGN,
        BTN_RESET,
        BTN_REFRESH,
        CHK_AUTOSTART,
        CHK_AUTOCORRECT,
        TAB_LAYOUTS,
        TAB_AUTOCORRECT,
        TAB_EXCEPTIONS,
        TAB_DATA,
        TAB_MORE,
        TAB_GUIDE,
        CHK_EARLY,
        CHK_TYPOS,
        CHK_DOUBLE_CAPS,
        CHK_TELEGRAM,
        CHK_CONTEXT,
        CHK_DOUBLE_SHIFT,
        CHK_BOTH_SHIFT,
        CHK_NOTIFY,
        CHK_SOUND,
        CHK_HISTORY,
        EDIT_PAUSE,
        EDIT_UNDO,
        BTN_SINGLE_SHIFT,
        BTN_SINGLE_CTRL,
        BTN_MANUAL_KEY,
        BTN_UNDO_KEY,
        BTN_SUSPEND_KEY,
        BTN_SEL_LAYOUT_KEY,
        BTN_SEL_CASE_KEY,
        BTN_SEL_TRANSLIT_KEY,
        EDIT_EXCEPTION_WORDS,
        BTN_CLEAR_HISTORY,
        BTN_CLEAR_RULES,
        BTN_THEME,
        BTN_TRAY,
        BTN_CHECK_UPDATES,
        CHK_UPDATES,
        CHK_INSTALL_ON_EXIT,
        BTN_OPEN_DATA,
        BTN_OPEN_CONFIG,
        BTN_ADD_PROCESS,
        BTN_REFRESH_PROCESSES,
        BTN_DATA_HISTORY,
        BTN_DATA_RULES,
        BTN_DATA_WORDS,
        BTN_DATA_SNIPPETS,
        BTN_DATA_DELETE,
        BTN_DATA_ACTION,
        BTN_DATA_ADD,
        BTN_SNIPPET_ADD,
        BTN_SNIPPET_NEW,
        CHK_SNIPPET_ENABLED,
        EDIT_DATA_WORD,
        EDIT_DATA_SEARCH,
        EDIT_HISTORY_LIMIT,
        EDIT_SNIPPET_TRIGGER,
        EDIT_SNIPPET_TEXT,
        BTN_HISTORY_LIMIT,
        BTN_EXPORT_CONFIG,
        BTN_IMPORT_CONFIG,
        BTN_RESET_CONFIG,
        BTN_OPEN_LOG,
        BTN_COPY_DIAG,
        BTN_BACKUPS,
        BTN_OPEN_GUIDE,
        BTN_OPEN_GUIDE_FOLDER,
    ];
    unsafe {
        for id in ids {
            let control = GetDlgItem(hwnd, id);
            if !control.is_null() {
                windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                    control,
                    WM_SETFONT,
                    app.body_font as usize,
                    1,
                );
            }
        }
    }
}

fn layout_controls(hwnd: HWND, app: &mut App) {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        GetClientRect(hwnd, &mut client);
    }
    let dpi = app.dpi;
    let client_width = client.right.max(win32::scale(MIN_CLIENT_WIDTH, dpi));
    let client_height = client.bottom.max(win32::scale(MIN_CLIENT_HEIGHT, dpi));
    let m = metrics(dpi, client_height);
    let s = |value: i32| win32::scale(value, dpi);
    let grid = content_grid(client_width, m.margin, dpi);
    let width = grid.width;
    let right = grid.right;
    let place = |id: i32, x: i32, y: i32, w: i32, h: i32| unsafe {
        let control = GetDlgItem(hwnd, id);
        if !control.is_null() {
            MoveWindow(control, x, y, w, h, 1);
        }
    };
    let place_all = |placements: &[Placement]| {
        for placement in placements {
            place(
                placement.id,
                placement.left,
                placement.top,
                placement.width,
                placement.height,
            );
        }
    };

    unsafe {
        let list = GetDlgItem(hwnd, LIST_ID);
        if !list.is_null() {
            let list_width = width - 2;
            let list_height = m.list_height - 2;
            MoveWindow(
                list,
                m.margin + 1,
                m.list_top + 1,
                list_width,
                list_height,
                1,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_SETITEMHEIGHT,
                0,
                s(38) as isize,
            );
            apply_round_region(list, list_width, list_height, s(20));
        }
    }
    place(
        BTN_ASSIGN,
        m.margin,
        m.button_top,
        m.assign_width,
        m.button_height,
    );
    place(
        BTN_RESET,
        m.margin + m.assign_width + m.gap,
        m.button_top,
        m.reset_width,
        m.button_height,
    );
    place(
        BTN_REFRESH,
        m.margin + m.assign_width + m.gap + m.reset_width + m.gap,
        m.button_top,
        m.refresh_width,
        m.button_height,
    );
    place(
        CHK_AUTOSTART,
        m.margin + m.checkbox_width + m.gap,
        m.checkbox_top,
        m.checkbox_width,
        m.checkbox_height,
    );
    place(
        CHK_AUTOCORRECT,
        m.margin,
        m.checkbox_top,
        m.checkbox_width,
        m.checkbox_height,
    );

    // Tab bar: six equal tabs with gaps, sized from the client width.
    place_all(&tab_placements(client_width, m.margin, dpi));

    // Autocorrection page: a three-column grid with a fixed gap, so buttons
    // and checkboxes never touch or overlap at any DPI.
    let gap = grid.gap;
    let col_width = grid.col_width;
    let x1 = grid.x1;
    let x2 = grid.x2;
    let x3 = grid.x3;
    place(CHK_EARLY, x1, s(132), col_width, s(24));
    place(CHK_TYPOS, x2, s(132), col_width, s(24));
    place(CHK_DOUBLE_CAPS, x3, s(132), col_width, s(24));
    place(CHK_TELEGRAM, x1, s(162), col_width, s(24));
    place(CHK_CONTEXT, x3, s(192), col_width, s(24));
    place(CHK_DOUBLE_SHIFT, x2, s(162), col_width, s(24));
    place(CHK_BOTH_SHIFT, x3, s(162), col_width, s(24));
    place(CHK_NOTIFY, x1, s(192), col_width, s(24));
    place(CHK_SOUND, x2, s(192), col_width, s(24));
    place(CHK_HISTORY, x1, s(222), col_width, s(24));
    place(BTN_CLEAR_HISTORY, x2, s(218), col_width, s(30));
    place(BTN_CLEAR_RULES, x3, s(218), col_width, s(30));
    place(EDIT_PAUSE, s(140), s(260), s(70), s(26));
    place(EDIT_UNDO, s(370), s(260), s(90), s(26));
    let single_width = (width - gap) / 2;
    place(BTN_SINGLE_SHIFT, x1, s(302), single_width, s(30));
    place(
        BTN_SINGLE_CTRL,
        x1 + single_width + gap,
        s(302),
        single_width,
        s(30),
    );
    place(BTN_MANUAL_KEY, x1, s(356), col_width, s(30));
    place(BTN_UNDO_KEY, x2, s(356), col_width, s(30));
    place(BTN_SUSPEND_KEY, x3, s(356), col_width, s(30));
    place(BTN_SEL_LAYOUT_KEY, x1, s(392), col_width, s(30));
    place(BTN_SEL_CASE_KEY, x2, s(392), col_width, s(30));
    place(BTN_SEL_TRANSLIT_KEY, x3, s(392), col_width, s(30));
    place(EDIT_EXCEPTION_WORDS, x1, s(446), width, s(52));

    // Exceptions page.
    unsafe {
        let process_list = GetDlgItem(hwnd, LIST_PROCESSES);
        if !process_list.is_null() {
            MoveWindow(
                process_list,
                m.margin,
                m.process_list_top,
                width,
                m.process_list_height,
                1,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                process_list,
                LB_SETITEMHEIGHT,
                0,
                s(54) as isize,
            );
        }
    }
    let add_width = s(200);
    let refresh_width = s(170);
    place(
        BTN_ADD_PROCESS,
        right - add_width - s(8) - refresh_width,
        s(70),
        add_width,
        s(32),
    );
    place(
        BTN_REFRESH_PROCESSES,
        right - refresh_width,
        s(70),
        refresh_width,
        s(32),
    );

    // Interface and updates page: the same gap grid as the autocorrection
    // page, so paired buttons never touch or overlap at any DPI.
    place_all(&more_page_placements(&grid, dpi));

    // Guide page: two buttons above the painted reference cards.
    place_all(&guide_page_placements(&grid, dpi));

    // Words and history page: mode buttons, owner-drawn list, action row.
    let data_placements = data_page_placements(&grid, dpi, app.settings_data_mode, m.status_top);
    place_all(&data_placements);
    unsafe {
        let data_list = GetDlgItem(hwnd, LIST_DATA);
        if !data_list.is_null() {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                data_list,
                LB_SETITEMHEIGHT,
                0,
                s(34) as isize,
            );
            if let Some(list) = data_placements
                .iter()
                .find(|placement| placement.id == LIST_DATA)
            {
                apply_round_region(data_list, list.width, list.height, s(20));
            }
        }
    }

    update_buttons(app);
}

fn page_entries() -> Vec<(i32, u8)> {
    let mut entries = vec![
        (LIST_ID, PAGE_LAYOUTS),
        (BTN_ASSIGN, PAGE_LAYOUTS),
        (BTN_RESET, PAGE_LAYOUTS),
        (BTN_REFRESH, PAGE_LAYOUTS),
        (CHK_AUTOSTART, PAGE_LAYOUTS),
        (CHK_AUTOCORRECT, PAGE_LAYOUTS),
        (CHK_EARLY, PAGE_AUTOCORRECT),
        (CHK_TYPOS, PAGE_AUTOCORRECT),
        (CHK_DOUBLE_CAPS, PAGE_AUTOCORRECT),
        (CHK_TELEGRAM, PAGE_AUTOCORRECT),
        (CHK_CONTEXT, PAGE_AUTOCORRECT),
        (CHK_DOUBLE_SHIFT, PAGE_AUTOCORRECT),
        (CHK_BOTH_SHIFT, PAGE_AUTOCORRECT),
        (CHK_NOTIFY, PAGE_AUTOCORRECT),
        (CHK_SOUND, PAGE_AUTOCORRECT),
        (CHK_HISTORY, PAGE_AUTOCORRECT),
        (EDIT_PAUSE, PAGE_AUTOCORRECT),
        (EDIT_UNDO, PAGE_AUTOCORRECT),
        (BTN_SINGLE_SHIFT, PAGE_AUTOCORRECT),
        (BTN_SINGLE_CTRL, PAGE_AUTOCORRECT),
        (BTN_MANUAL_KEY, PAGE_AUTOCORRECT),
        (BTN_UNDO_KEY, PAGE_AUTOCORRECT),
        (BTN_SUSPEND_KEY, PAGE_AUTOCORRECT),
        (BTN_SEL_LAYOUT_KEY, PAGE_AUTOCORRECT),
        (BTN_SEL_CASE_KEY, PAGE_AUTOCORRECT),
        (BTN_SEL_TRANSLIT_KEY, PAGE_AUTOCORRECT),
        (EDIT_EXCEPTION_WORDS, PAGE_AUTOCORRECT),
        (BTN_CLEAR_HISTORY, PAGE_AUTOCORRECT),
        (BTN_CLEAR_RULES, PAGE_AUTOCORRECT),
        (LIST_PROCESSES, PAGE_EXCEPTIONS),
        (BTN_ADD_PROCESS, PAGE_EXCEPTIONS),
        (BTN_REFRESH_PROCESSES, PAGE_EXCEPTIONS),
        (BTN_THEME, PAGE_MORE),
        (BTN_TRAY, PAGE_MORE),
        (BTN_CHECK_UPDATES, PAGE_MORE),
        (CHK_UPDATES, PAGE_MORE),
        (CHK_INSTALL_ON_EXIT, PAGE_MORE),
        (BTN_OPEN_DATA, PAGE_MORE),
        (BTN_OPEN_CONFIG, PAGE_MORE),
        (BTN_EXPORT_CONFIG, PAGE_MORE),
        (BTN_IMPORT_CONFIG, PAGE_MORE),
        (BTN_RESET_CONFIG, PAGE_MORE),
        (BTN_OPEN_LOG, PAGE_MORE),
        (BTN_COPY_DIAG, PAGE_MORE),
        (LIST_DATA, PAGE_DATA),
        (BTN_DATA_HISTORY, PAGE_DATA),
        (BTN_DATA_RULES, PAGE_DATA),
        (BTN_DATA_WORDS, PAGE_DATA),
        (BTN_DATA_SNIPPETS, PAGE_DATA),
        (BTN_DATA_DELETE, PAGE_DATA),
        (BTN_DATA_ACTION, PAGE_DATA),
        (EDIT_DATA_WORD, PAGE_DATA),
        (BTN_DATA_ADD, PAGE_DATA),
        (EDIT_DATA_SEARCH, PAGE_DATA),
        (EDIT_HISTORY_LIMIT, PAGE_DATA),
        (BTN_HISTORY_LIMIT, PAGE_DATA),
        (EDIT_SNIPPET_TRIGGER, PAGE_DATA),
        (EDIT_SNIPPET_TEXT, PAGE_DATA),
        (BTN_SNIPPET_ADD, PAGE_DATA),
        (BTN_SNIPPET_NEW, PAGE_DATA),
        (CHK_SNIPPET_ENABLED, PAGE_DATA),
        (BTN_BACKUPS, PAGE_MORE),
        (BTN_OPEN_GUIDE, PAGE_GUIDE),
        (BTN_OPEN_GUIDE_FOLDER, PAGE_GUIDE),
    ];
    entries.extend([
        (TAB_LAYOUTS, u8::MAX),
        (TAB_AUTOCORRECT, u8::MAX),
        (TAB_EXCEPTIONS, u8::MAX),
        (TAB_DATA, u8::MAX),
        (TAB_MORE, u8::MAX),
        (TAB_GUIDE, u8::MAX),
    ]);
    entries
}

fn refresh_page(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let page = app.settings_page;
    for (id, entry_page) in page_entries() {
        if entry_page == u8::MAX {
            continue;
        }
        unsafe {
            let control = GetDlgItem(hwnd, id);
            if !control.is_null() {
                ShowWindow(control, if entry_page == page { 5 } else { 0 });
            }
        }
    }
    if page == PAGE_AUTOCORRECT {
        fill_autocorrect_controls(app);
    } else if page == PAGE_EXCEPTIONS {
        fill_process_controls(app);
    } else if page == PAGE_MORE {
        fill_more_controls(app);
    } else if page == PAGE_DATA {
        fill_data_controls(app);
    }
    update_buttons(app);
}

fn switch_page(app: &mut App, page: u8) {
    if app.settings.is_null() || app.settings_page == page {
        return;
    }
    apply_text_edits(app);
    app.settings_page = page;
    app.config.interface.settings_tab = page_key(page).to_string();
    app.ui_state_dirty = true;
    refresh_page(app);
    unsafe {
        win32::invalidate(app.settings);
    }
}

fn action_label(action: ModifierAction) -> &'static str {
    match action {
        ModifierAction::Off => "выключен",
        ModifierAction::SwitchLayout => "сменить раскладку",
        ModifierAction::TranslateWord => "исправить слово",
    }
}

fn theme_label(theme: ThemeMode) -> &'static str {
    match theme {
        ThemeMode::System => "системная",
        ThemeMode::Dark => "тёмная",
        ThemeMode::Light => "светлая",
    }
}

fn tray_label(indicator: TrayIndicator) -> &'static str {
    match indicator {
        TrayIndicator::Flags => "флаги",
        TrayIndicator::Letters => "буквы языка",
    }
}

fn set_control_text(hwnd: HWND, id: i32, text: &str) {
    let wide = win32::to_wide(text);
    unsafe {
        let control = GetDlgItem(hwnd, id);
        if !control.is_null() {
            SetWindowTextW(control, wide.as_ptr());
            win32::invalidate(control);
        }
    }
}

fn field_text(hwnd: HWND, id: i32) -> String {
    let control = unsafe { GetDlgItem(hwnd, id) };
    if control.is_null() {
        return String::new();
    }
    let mut buffer = [0u16; 16384];
    let length = unsafe { GetWindowTextW(control, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..length as usize])
    }
}

fn fill_autocorrect_controls(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let auto = &app.config.autocorrect;
    set_control_text(hwnd, EDIT_PAUSE, &auto.pause_ms.to_string());
    set_control_text(hwnd, EDIT_UNDO, &auto.undo_timeout_ms.to_string());
    set_control_text(
        hwnd,
        BTN_SINGLE_SHIFT,
        &format!("Одиночный Shift: {}", action_label(auto.single_shift)),
    );
    set_control_text(
        hwnd,
        BTN_SINGLE_CTRL,
        &format!("Одиночный Ctrl: {}", action_label(auto.single_ctrl)),
    );
    set_control_text(
        hwnd,
        BTN_MANUAL_KEY,
        &format!(
            "Исправить слово: {}",
            hotkeys::format_hotkey(&auto.manual_key)
        ),
    );
    set_control_text(
        hwnd,
        BTN_UNDO_KEY,
        &format!("Отменить: {}", hotkeys::format_hotkey(&auto.undo_hotkey)),
    );
    set_control_text(
        hwnd,
        BTN_SUSPEND_KEY,
        &format!(
            "Пауза автокоррекции: {}",
            hotkeys::format_hotkey(&auto.suspend_hotkey)
        ),
    );
    set_control_text(
        hwnd,
        BTN_SEL_LAYOUT_KEY,
        &format!(
            "Другая раскладка: {}",
            hotkeys::format_hotkey(&auto.selection_layout_hotkey)
        ),
    );
    set_control_text(
        hwnd,
        BTN_SEL_CASE_KEY,
        &format!(
            "Регистр выделенного: {}",
            hotkeys::format_hotkey(&auto.selection_case_hotkey)
        ),
    );
    set_control_text(
        hwnd,
        BTN_SEL_TRANSLIT_KEY,
        &format!(
            "Транслитерация: {}",
            hotkeys::format_hotkey(&auto.selection_translit_hotkey)
        ),
    );
    set_control_text(
        hwnd,
        EDIT_EXCEPTION_WORDS,
        &app.config.exceptions.words.join(", "),
    );
}

fn fill_process_controls(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let mut entries: Vec<processes::ProcessEntry> = processes::windowed_processes()
        .into_iter()
        .map(|process| processes::ProcessEntry {
            excepted: app.config.exceptions.is_process_excepted(&process.name),
            name: process.name,
            path: process.path,
            running: true,
        })
        .collect();
    let mut seen: std::collections::BTreeSet<String> = entries
        .iter()
        .map(|entry| entry.name.to_lowercase())
        .collect();
    for configured in &app.config.exceptions.processes {
        let name = processes::file_name(configured);
        if name.is_empty() {
            continue;
        }
        if !configured.contains('\\')
            && !configured.contains('/')
            && !seen.contains(&name.to_lowercase())
        {
            // A bare name in the default list is kept for matching but is not
            // shown until that program actually runs.
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        entries.push(processes::ProcessEntry {
            name,
            path: configured.clone(),
            running: false,
            excepted: true,
        });
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    app.exception_processes = entries;

    let list = unsafe { GetDlgItem(hwnd, LIST_PROCESSES) };
    if list.is_null() {
        return;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (index, entry) in app.exception_processes.iter().enumerate() {
            let text = win32::to_wide(&entry.name);
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_ADDSTRING,
                0,
                text.as_ptr() as isize,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_SETITEMDATA,
                index,
                index as isize,
            );
        }
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
            list,
            LB_SETITEMHEIGHT,
            0,
            win32::scale(54, app.dpi) as isize,
        );
        win32::invalidate(list);
        win32::invalidate(hwnd);
    }
}

fn reload_processes(app: &mut App) {
    fill_process_controls(app);
    app.set_status("Список программ обновлён.", false);
}

fn toggle_process_exception(app: &mut App, index: usize) {
    let Some(entry) = app.exception_processes.get(index).cloned() else {
        return;
    };
    if entry.excepted {
        app.config.exceptions.remove_process(&entry.name);
        app.persist_settings(&format!("Автокоррекция включена для {}.", entry.name));
    } else {
        let value = if entry.path.is_empty() {
            entry.name.clone()
        } else {
            entry.path.clone()
        };
        app.config.exceptions.add_process(&value);
        app.persist_settings(&format!("Автокоррекция выключена для {}.", entry.name));
    }
}

fn choose_program(hwnd: HWND) -> Option<String> {
    let mut file = vec![0u16; 1024];
    let filter = win32::to_wide("Программы (*.exe)\0*.exe\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Добавить программу в исключения");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let length = file
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(file.len());
    if length == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&file[..length]))
}

fn add_process_from_explorer(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let Some(path) = choose_program(app.settings) else {
        return;
    };
    let name = processes::file_name(&path);
    if name.is_empty() {
        return;
    }
    if app.config.exceptions.contains_process(&path) {
        app.set_status(format!("{name} уже в исключениях."), false);
        return;
    }
    app.config.exceptions.add_process(&path);
    app.persist_settings(&format!("В исключения добавлено: {name}."));
}

/// Set when the second press of a double click lands on a process switch.
/// The first click already toggled on its WM_LBUTTONUP, so the matching
/// second WM_LBUTTONUP must not toggle the row back.
static PROCESS_LIST_SKIP_LBUTTONUP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn process_list_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let old_proc = original_proc(hwnd);
    match message {
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);
            theme::fill(hdc, &client, theme::window_bg());
            return 1;
        }
        WM_MOUSEMOVE => update_list_hover(hwnd, lparam),
        WM_MOUSELEAVE => {
            untrack_leave(hwnd);
            set_list_hover(hwnd, -1);
        }
        WM_PAINT if paint_empty_list(hwnd) => return 0,
        WM_NCDESTROY => {
            untrack_leave(hwnd);
            set_list_hover(hwnd, -1);
            forget_subclass(hwnd);
            return match old_proc {
                Some(old) => CallWindowProcW(Some(old), hwnd, message, wparam, lparam),
                None => DefWindowProcW(hwnd, message, wparam, lparam),
            };
        }
        WM_LBUTTONDOWN => {
            // A new press starts a new gesture; never carry a stale skip over.
            PROCESS_LIST_SKIP_LBUTTONUP.store(false, Ordering::Relaxed);
        }
        WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
            let result = windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd,
                LB_ITEMFROMPOINT,
                0,
                lparam,
            );
            let outside = (result >> 16) & 1;
            let index = (result & 0xFFFF) as usize;
            let app_ptr = GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *mut App;
            if outside == 0 && !app_ptr.is_null() {
                let app = &mut *app_ptr;
                if index < app.exception_processes.len() {
                    let mut row: RECT = std::mem::zeroed();
                    windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                        hwnd,
                        LB_GETITEMRECT,
                        index,
                        &mut row as *mut RECT as isize,
                    );
                    let x = ((lparam as u32) & 0xFFFF) as u16 as i16 as i32;
                    if process_toggle_hit(&row, app.dpi, x) {
                        if message == WM_LBUTTONDBLCLK {
                            PROCESS_LIST_SKIP_LBUTTONUP.store(true, Ordering::Relaxed);
                        } else if !PROCESS_LIST_SKIP_LBUTTONUP.swap(false, Ordering::Relaxed) {
                            toggle_process_exception(app, index);
                        }
                        return 0;
                    }
                    if message == WM_LBUTTONDBLCLK {
                        toggle_process_exception(app, index);
                        return 0;
                    }
                }
            }
        }
        WM_KEYDOWN if wparam == VK_RETURN as usize || wparam == VK_SPACE as usize => {
            let index =
                windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, LB_GETCURSEL, 0, 0);
            let app_ptr = GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *mut App;
            if index >= 0 && !app_ptr.is_null() {
                let app = &mut *app_ptr;
                if (index as usize) < app.exception_processes.len() {
                    toggle_process_exception(app, index as usize);
                    return 0;
                }
            }
        }
        _ => {}
    }
    if let Some(old_proc) = old_proc {
        CallWindowProcW(Some(old_proc), hwnd, message, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

fn fill_more_controls(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    set_control_text(
        hwnd,
        BTN_THEME,
        &format!("Тема: {}", theme_label(app.config.interface.theme)),
    );
    set_control_text(
        hwnd,
        BTN_TRAY,
        &format!(
            "Индикатор в трее: {}",
            tray_label(app.config.interface.tray_indicator)
        ),
    );
    let backups = crate::config::list_backups(&Config::path()).len();
    set_control_text(hwnd, BTN_BACKUPS, &format!("Резервные копии ({backups})…"));
    unsafe {
        win32::invalidate(hwnd);
    }
}

fn list_send(list: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(list, message, wparam, lparam)
    }
}

fn selected_data_index(app: &App) -> Option<usize> {
    let hwnd = app.settings;
    if hwnd.is_null() {
        return None;
    }
    let list = unsafe { GetDlgItem(hwnd, LIST_DATA) };
    if list.is_null() {
        return None;
    }
    let selected = list_send(list, LB_GETCURSEL, 0, 0);
    if selected >= 0 {
        Some(selected as usize)
    } else {
        None
    }
}

fn visible_history(app: &App) -> Vec<history::Pair> {
    history::search_recent(&app.history_query, DATA_HISTORY_VISIBLE_LIMIT)
}

fn data_items(app: &App) -> Vec<String> {
    match app.settings_data_mode {
        DATA_HISTORY => visible_history(app)
            .into_iter()
            .map(|pair| format!("{}  →  {}", pair.from, pair.to))
            .collect(),
        DATA_RULES => app
            .config
            .rules
            .layout_rules
            .iter()
            .map(|(word, target)| {
                let lower = target.to_ascii_lowercase();
                let label = match lower.as_str() {
                    "ru" => "русская",
                    "en" => "английская",
                    other => other,
                };
                format!("{word}  →  {label}")
            })
            .collect(),
        DATA_SNIPPETS => app
            .config
            .snippets
            .iter()
            .map(|snippet| {
                let preview = snippet
                    .replacement
                    .replace('\n', "\\n")
                    .replace('\t', "\\t");
                let prefix = if snippet.enabled { "" } else { "[выкл] " };
                format!("{prefix}{}  →  {preview}", snippet.trigger)
            })
            .collect(),
        _ => app.config.rules.custom_words.clone(),
    }
}

fn fill_data_controls(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let mode = app.settings_data_mode;
    for (id, label) in [
        (BTN_DATA_HISTORY, "История"),
        (BTN_DATA_RULES, "Правила"),
        (BTN_DATA_WORDS, "Свои слова"),
        (BTN_DATA_SNIPPETS, "Сниппеты"),
    ] {
        set_control_text(hwnd, id, label);
    }
    let show_words = mode == DATA_WORDS;
    let show_action = mode == DATA_HISTORY;
    let show_snippets = mode == DATA_SNIPPETS;
    if show_snippets
        && app
            .editing_snippet
            .is_some_and(|index| index >= app.config.snippets.len())
    {
        reset_snippet_editor(app);
    }
    if field_text(hwnd, EDIT_DATA_SEARCH) != app.history_query {
        set_control_text(hwnd, EDIT_DATA_SEARCH, &app.history_query);
    }
    let limit_text = app.config.history.limit.to_string();
    if field_text(hwnd, EDIT_HISTORY_LIMIT) != limit_text {
        set_control_text(hwnd, EDIT_HISTORY_LIMIT, &limit_text);
    }
    let snippet_add_label = if app.editing_snippet.is_some() {
        "Сохранить"
    } else {
        "Добавить сниппет"
    };
    if field_text(hwnd, BTN_SNIPPET_ADD) != snippet_add_label {
        set_control_text(hwnd, BTN_SNIPPET_ADD, snippet_add_label);
    }
    for (id, visible) in [
        (EDIT_DATA_WORD, show_words),
        (BTN_DATA_ADD, show_words),
        (EDIT_SNIPPET_TRIGGER, show_snippets),
        (EDIT_SNIPPET_TEXT, show_snippets),
        (BTN_SNIPPET_ADD, show_snippets),
        (BTN_SNIPPET_NEW, show_snippets),
        (CHK_SNIPPET_ENABLED, show_snippets),
        (BTN_DATA_ACTION, show_action),
        (EDIT_DATA_SEARCH, show_action),
        (EDIT_HISTORY_LIMIT, show_action),
        (BTN_HISTORY_LIMIT, show_action),
    ] {
        let control = unsafe { GetDlgItem(hwnd, id) };
        if !control.is_null() {
            unsafe {
                ShowWindow(control, if visible { SW_SHOW } else { SW_HIDE });
            }
        }
    }
    let list = unsafe { GetDlgItem(hwnd, LIST_DATA) };
    if list.is_null() {
        return;
    }
    list_send(list, LB_RESETCONTENT, 0, 0);
    let items = data_items(app);
    for item in &items {
        let text = win32::to_wide(item);
        list_send(list, LB_ADDSTRING, 0, text.as_ptr() as isize);
    }
    if show_snippets {
        if let Some(index) = app.editing_snippet {
            if index < items.len() {
                list_send(list, LB_SETCURSEL, index, 0);
            } else {
                reset_snippet_editor(app);
            }
        }
    }
    unsafe {
        win32::invalidate(list);
    }
}

fn list_item_text(list: HWND, index: u32) -> String {
    let length = list_send(list, LB_GETTEXTLEN, index as usize, 0);
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    list_send(
        list,
        LB_GETTEXT,
        index as usize,
        buffer.as_mut_ptr() as isize,
    );
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn refresh_data_view(app: &mut App) {
    refresh_page(app);
    if !app.settings.is_null() {
        unsafe {
            win32::invalidate(app.settings);
        }
    }
}

fn switch_data_mode(app: &mut App, mode: u8) {
    if app.settings_data_mode == mode {
        return;
    }
    app.settings_data_mode = mode;
    app.config.interface.data_mode = data_mode_key(mode).to_string();
    app.ui_state_dirty = true;
    if !app.settings.is_null() {
        layout_controls(app.settings, app);
    }
    refresh_data_view(app);
}

fn apply_history_limit(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let raw = field_text(hwnd, EDIT_HISTORY_LIMIT);
    let limit = match raw.trim().parse::<usize>() {
        Ok(value) if (history::MIN_LIMIT..=history::MAX_LIMIT).contains(&value) => value,
        _ => {
            set_control_text(
                hwnd,
                EDIT_HISTORY_LIMIT,
                &app.config.history.limit.to_string(),
            );
            app.set_status(
                format!(
                    "Лимит истории должен быть числом от {} до {}.",
                    history::MIN_LIMIT,
                    history::MAX_LIMIT
                ),
                true,
            );
            return;
        }
    };
    let previous = app.config.history.limit;
    if previous != limit {
        app.config.history.limit = limit;
        if let Err(error) = app.config.save() {
            app.config.history.limit = previous;
            set_control_text(hwnd, EDIT_HISTORY_LIMIT, &previous.to_string());
            app.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
            return;
        }
        app.config.migrated_from_v1 = false;
        app.sync_autocorrect();
        app.update_tray(true);
    }
    match history::trim_to(limit) {
        Ok(remaining) => app.set_status(
            format!("Лимит истории: {limit}. В файле оставлено записей: {remaining}."),
            false,
        ),
        Err(error) => app.set_status(
            format!("Лимит сохранён, но не удалось сократить историю: {error}"),
            true,
        ),
    }
    refresh_data_view(app);
}

fn delete_selected_data(app: &mut App) {
    let Some(index) = selected_data_index(app) else {
        app.set_status("Выберите запись в списке.", true);
        return;
    };
    match app.settings_data_mode {
        DATA_HISTORY => {
            let Some(pair) = visible_history(app).get(index).cloned() else {
                return;
            };
            match history::remove(&pair) {
                Ok(()) => {
                    app.set_status(
                        format!("Удалено из истории: {} → {}", pair.from, pair.to),
                        false,
                    );
                    refresh_data_view(app);
                }
                Err(error) => {
                    app.set_status(format!("Не удалось обновить историю: {error}"), true);
                }
            }
        }
        DATA_RULES => {
            let key = app.config.rules.layout_rules.keys().nth(index).cloned();
            let Some(key) = key else {
                return;
            };
            app.config.rules.layout_rules.remove(&key);
            app.persist_settings(&format!("Правило для «{key}» удалено."));
        }
        DATA_WORDS => {
            if index >= app.config.rules.custom_words.len() {
                return;
            }
            let word = app.config.rules.custom_words.remove(index);
            app.persist_settings(&format!("Слово «{word}» удалено."));
        }
        DATA_SNIPPETS => {
            if index >= app.config.snippets.len() {
                return;
            }
            let snippet = app.config.snippets.remove(index);
            reset_snippet_editor(app);
            app.persist_settings(&format!("Сниппет «{}» удалён.", snippet.trigger));
        }
        _ => {}
    }
}

fn add_history_to_exceptions(app: &mut App) {
    let Some(index) = selected_data_index(app) else {
        app.set_status("Выберите запись в истории.", true);
        return;
    };
    let Some(pair) = visible_history(app).get(index).cloned() else {
        return;
    };
    let before = app.config.exceptions.words.len();
    app.config.exceptions.add_word(&pair.from);
    if app.config.exceptions.words.len() == before {
        app.set_status(
            format!("Слово «{}» уже есть в исключениях.", pair.from),
            false,
        );
        return;
    }
    app.persist_settings(&format!("Слово «{}» добавлено в исключения.", pair.from));
}

fn add_custom_word(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let raw = field_text(hwnd, EDIT_DATA_WORD);
    let word = raw.trim();
    if word.is_empty() {
        app.set_status("Введите слово для добавления.", true);
        return;
    }
    let normalized = dictionary::normalize(word);
    if !normalized
        .chars()
        .all(|ch| ch.is_alphabetic() || ch == '\'')
    {
        app.set_status("Слово может содержать только буквы и апостроф.", true);
        return;
    }
    if app
        .config
        .rules
        .custom_words
        .iter()
        .any(|entry| dictionary::normalize(entry) == normalized)
    {
        app.set_status(format!("Слово «{word}» уже добавлено."), false);
        return;
    }
    let word = word.to_string();
    app.config.rules.custom_words.push(word.clone());
    set_control_text(hwnd, EDIT_DATA_WORD, "");
    app.persist_settings(&format!("Слово «{word}» добавлено."));
}

/// True when the snippet editor holds edits that would be lost by switching
/// to another snippet or starting a new one. Stored snippets are compared by
/// their validated form so CRLF line breaks and surrounding trigger spaces do
/// not count as unsaved changes.
fn snippet_fields_differ(
    trigger: &str,
    text: &str,
    enabled: bool,
    current: Option<&snippets::Snippet>,
) -> bool {
    match current {
        Some(snippet) => match snippets::validate(trigger, text) {
            Ok((trigger, replacement)) => {
                trigger != snippet.trigger
                    || replacement != snippets::normalize_newlines(&snippet.replacement)
                    || enabled != snippet.enabled
            }
            Err(_) => true,
        },
        None => !trigger.trim().is_empty() || !text.is_empty() || !enabled,
    }
}

fn snippet_draft_dirty(app: &App) -> bool {
    if app.settings.is_null() {
        return false;
    }
    let hwnd = app.settings;
    let trigger = field_text(hwnd, EDIT_SNIPPET_TRIGGER);
    let text = field_text(hwnd, EDIT_SNIPPET_TEXT);
    let current = app
        .editing_snippet
        .and_then(|index| app.config.snippets.get(index));
    snippet_fields_differ(&trigger, &text, app.snippet_enabled, current)
}

/// Returns true when it is safe to replace the snippet editor contents,
/// asking the person first if there are unsaved edits.
fn confirm_discard_snippet_draft(app: &App) -> bool {
    if !snippet_draft_dirty(app) {
        return true;
    }
    let text = win32::to_wide(
        "В редакторе сниппета есть несохранённые изменения.\nПродолжить и потерять их?",
    );
    let caption = win32::to_wide("MyKeySwitch");
    let answer = unsafe {
        MessageBoxW(
            app.settings,
            text.as_ptr(),
            caption.as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        )
    };
    answer == IDYES
}

fn restore_snippet_selection(app: &App) {
    if app.settings.is_null() {
        return;
    }
    let list = unsafe { GetDlgItem(app.settings, LIST_DATA) };
    if list.is_null() {
        return;
    }
    let selection = app
        .editing_snippet
        .filter(|index| *index < app.config.snippets.len())
        .unwrap_or(usize::MAX);
    list_send(list, LB_SETCURSEL, selection, 0);
    unsafe {
        win32::invalidate(list);
    }
}

fn reset_snippet_editor(app: &mut App) {
    app.editing_snippet = None;
    app.snippet_enabled = true;
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    set_control_text(hwnd, EDIT_SNIPPET_TRIGGER, "");
    set_control_text(hwnd, EDIT_SNIPPET_TEXT, "");
    set_control_text(hwnd, BTN_SNIPPET_ADD, "Добавить сниппет");
    let list = unsafe { GetDlgItem(hwnd, LIST_DATA) };
    if !list.is_null() {
        list_send(list, LB_SETCURSEL, usize::MAX, 0);
    }
    update_buttons(app);
    unsafe {
        win32::invalidate(hwnd);
    }
}

/// Multiline EDIT controls only render CRLF as line breaks; config text uses LF.
fn snippet_edit_text(template: &str) -> String {
    snippets::normalize_newlines(template).replace('\n', "\r\n")
}

fn edit_snippet(app: &mut App, index: usize) {
    if app.settings.is_null() {
        return;
    }
    let Some(snippet) = app.config.snippets.get(index).cloned() else {
        return;
    };
    let hwnd = app.settings;
    app.editing_snippet = Some(index);
    app.snippet_enabled = snippet.enabled;
    set_control_text(hwnd, EDIT_SNIPPET_TRIGGER, &snippet.trigger);
    set_control_text(
        hwnd,
        EDIT_SNIPPET_TEXT,
        &snippet_edit_text(&snippet.replacement),
    );
    set_control_text(hwnd, BTN_SNIPPET_ADD, "Сохранить");
    app.set_status(
        format!(
            "Редактирование сниппета «{}»: измените поля и нажмите «Сохранить».",
            snippet.trigger
        ),
        false,
    );
    update_buttons(app);
    unsafe {
        win32::invalidate(hwnd);
    }
}

fn toggle_snippet_enabled(app: &mut App) {
    app.snippet_enabled = !app.snippet_enabled;
    if !app.settings.is_null() {
        let checkbox = unsafe { GetDlgItem(app.settings, CHK_SNIPPET_ENABLED) };
        if !checkbox.is_null() {
            unsafe {
                win32::invalidate(checkbox);
            }
        }
    }
}

fn save_snippet(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    if let Some(index) = app.editing_snippet {
        if index >= app.config.snippets.len() {
            reset_snippet_editor(app);
            app.set_status(
                "Выбранный сниппет больше не существует. Форма очищена.",
                true,
            );
            return;
        }
    }
    let raw_trigger = field_text(hwnd, EDIT_SNIPPET_TRIGGER);
    let raw_text = field_text(hwnd, EDIT_SNIPPET_TEXT);
    let (trigger, replacement) = match snippets::validate(&raw_trigger, &raw_text) {
        Ok(pair) => pair,
        Err(error) => {
            app.set_status(error, true);
            return;
        }
    };
    if snippets::trigger_in_use(&app.config.snippets, &trigger, app.editing_snippet) {
        app.set_status(format!("Сниппет с триггером «{trigger}» уже есть."), true);
        return;
    }
    let enabled = app.snippet_enabled;
    let message = if let Some(index) = app.editing_snippet {
        let snippet = &mut app.config.snippets[index];
        snippet.trigger = trigger.clone();
        snippet.replacement = replacement;
        snippet.enabled = enabled;
        format!("Сниппет «{trigger}» сохранён.")
    } else {
        let mut snippet = snippets::Snippet::new(&trigger, &replacement);
        snippet.enabled = enabled;
        app.config.snippets.push(snippet);
        format!("Сниппет «{trigger}» добавлен.")
    };
    reset_snippet_editor(app);
    app.persist_settings(&message);
}

fn split_list(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn flush_text_edits(app: &mut App) {
    apply_text_edits(app);
}

fn apply_text_edits(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let page = app.settings_page;
    let mut pause = app.config.autocorrect.pause_ms;
    let mut undo = app.config.autocorrect.undo_timeout_ms;
    let mut words = app.config.exceptions.words.clone();
    let mut errors: Vec<&'static str> = Vec::new();

    // Only read the fields that belong to the page currently on screen.
    // The other page's edits may not have been filled yet and would be empty.
    if page == PAGE_AUTOCORRECT {
        let pause_text = field_text(hwnd, EDIT_PAUSE);
        match pause_text.trim().parse::<u32>() {
            Ok(value) => pause = value.clamp(100, 5_000),
            Err(_) => {
                set_control_text(hwnd, EDIT_PAUSE, &pause.to_string());
                errors.push("Пауза должна быть числом от 100 до 5000 мс.");
            }
        }
        let undo_text = field_text(hwnd, EDIT_UNDO);
        match undo_text.trim().parse::<u32>() {
            Ok(value) => undo = value.clamp(1_000, 120_000),
            Err(_) => {
                set_control_text(hwnd, EDIT_UNDO, &undo.to_string());
                errors.push("Таймаут отмены должен быть от 1000 до 120000 мс.");
            }
        }
        words = split_list(&field_text(hwnd, EDIT_EXCEPTION_WORDS));
    }

    let changed = app.config.autocorrect.pause_ms != pause
        || app.config.autocorrect.undo_timeout_ms != undo
        || app.config.exceptions.words != words;
    if !changed {
        if !errors.is_empty() {
            app.set_status(errors.join(" "), true);
        }
        return;
    }

    app.config.autocorrect.pause_ms = pause;
    app.config.autocorrect.undo_timeout_ms = undo;
    app.config.exceptions.words = words;
    let saved = app.persist_settings("Настройки сохранены.");
    if saved && !errors.is_empty() {
        app.set_status(errors.join(" "), true);
    }
}

fn cycle_single_shift(app: &mut App) {
    app.config.autocorrect.single_shift = match app.config.autocorrect.single_shift {
        ModifierAction::Off => ModifierAction::SwitchLayout,
        ModifierAction::SwitchLayout => ModifierAction::TranslateWord,
        ModifierAction::TranslateWord => ModifierAction::Off,
    };
    app.persist_settings("Настройка одиночного Shift сохранена.");
}

fn cycle_single_ctrl(app: &mut App) {
    app.config.autocorrect.single_ctrl = match app.config.autocorrect.single_ctrl {
        ModifierAction::Off => ModifierAction::SwitchLayout,
        ModifierAction::SwitchLayout => ModifierAction::TranslateWord,
        ModifierAction::TranslateWord => ModifierAction::Off,
    };
    app.persist_settings("Настройка одиночного Ctrl сохранена.");
}

fn cycle_theme(app: &mut App) {
    app.config.interface.theme = match app.config.interface.theme {
        ThemeMode::System => ThemeMode::Dark,
        ThemeMode::Dark => ThemeMode::Light,
        ThemeMode::Light => ThemeMode::System,
    };
    app.apply_theme();
    app.persist_settings("Тема интерфейса изменена.");
}

fn cycle_tray(app: &mut App) {
    app.config.interface.tray_indicator = match app.config.interface.tray_indicator {
        TrayIndicator::Flags => TrayIndicator::Letters,
        TrayIndicator::Letters => TrayIndicator::Flags,
    };
    app.update_tray(true);
    app.persist_settings("Индикатор в трее изменён.");
}

fn toggle_config_checkbox(app: &mut App, id: i32) {
    let auto = &mut app.config.autocorrect;
    match id {
        CHK_AUTOCORRECT => {
            app.toggle_autocorrect();
            return;
        }
        CHK_EARLY => auto.early_switch = !auto.early_switch,
        CHK_TYPOS => auto.correct_typos = !auto.correct_typos,
        CHK_DOUBLE_CAPS => auto.fix_double_caps = !auto.fix_double_caps,
        CHK_TELEGRAM => auto.telegram_at = !auto.telegram_at,
        CHK_CONTEXT => auto.use_context = !auto.use_context,
        CHK_DOUBLE_SHIFT => auto.double_shift = !auto.double_shift,
        CHK_BOTH_SHIFT => auto.both_shift_toggle = !auto.both_shift_toggle,
        CHK_NOTIFY => app.config.notifications.enabled = !app.config.notifications.enabled,
        CHK_SOUND => app.config.notifications.sound = !app.config.notifications.sound,
        CHK_HISTORY => app.config.history.enabled = !app.config.history.enabled,
        CHK_UPDATES => app.config.updates.enabled = !app.config.updates.enabled,
        CHK_INSTALL_ON_EXIT => {
            app.config.updates.install_on_exit = !app.config.updates.install_on_exit
        }
        _ => return,
    }
    app.persist_settings("Настройка сохранена.");
}

fn clear_history(app: &mut App) {
    match history::clear() {
        Ok(()) => {
            app.persist_settings("История исправлений очищена.");
        }
        Err(error) => {
            app.set_status(format!("Не удалось очистить историю: {error}"), true);
        }
    }
}

fn clear_rules(app: &mut App) {
    if app.config.rules.layout_rules.is_empty() {
        app.set_status("Правил раскладки пока нет.", false);
        return;
    }
    app.config.rules.layout_rules.clear();
    app.persist_settings("Правила раскладки очищены.");
}

fn open_guide(app: &mut App) {
    match crate::guide::open() {
        Ok(()) => app.set_status("Инструкция USER_GUIDE.pdf открыта.", false),
        Err(error) => app.set_status(format!("Не удалось открыть инструкцию: {error:#}"), true),
    }
}

fn open_guide_folder(app: &mut App) {
    match crate::guide::open_folder() {
        Ok(()) => app.set_status("Открыта папка с инструкцией.", false),
        Err(error) => app.set_status(
            format!("Не удалось открыть папку с инструкцией: {error:#}"),
            true,
        ),
    }
}

fn open_data_folder(app: &mut App) {
    let path = history::path()
        .parent()
        .map(|path| path.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    match std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
    {
        Ok(_) => app.set_status(format!("Открыта папка {}", path.display()), false),
        Err(error) => app.set_status(format!("Не удалось открыть папку: {error}"), true),
    }
}

fn open_config(app: &mut App) {
    let path = crate::config::Config::path();
    match std::process::Command::new("notepad.exe").arg(&path).spawn() {
        Ok(_) => app.set_status(format!("Открыт {}", path.display()), false),
        Err(error) => app.set_status(format!("Не удалось открыть config.json: {error}"), true),
    }
}

fn dialog_path(file: &[u16]) -> Option<PathBuf> {
    let length = file
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(file.len());
    if length == 0 {
        None
    } else {
        Some(PathBuf::from(String::from_utf16_lossy(&file[..length])))
    }
}

fn choose_config_export_path(hwnd: HWND) -> Option<PathBuf> {
    let mut file = vec![0u16; 1024];
    for (slot, unit) in file.iter_mut().zip("config.json".encode_utf16()) {
        *slot = unit;
    }
    let filter = win32::to_wide("Настройки MyKeySwitch (*.json)\0*.json\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Экспорт настроек MyKeySwitch");
    let extension = win32::to_wide("json");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    dialog_path(&file)
}

fn choose_config_import_path(hwnd: HWND) -> Option<PathBuf> {
    let mut file = vec![0u16; 1024];
    let filter = win32::to_wide("Настройки MyKeySwitch (*.json)\0*.json\0Все файлы (*.*)\0*.*\0");
    let title = win32::to_wide("Импорт настроек MyKeySwitch");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    dialog_path(&file)
}

fn export_config(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let Some(path) = choose_config_export_path(app.settings) else {
        return;
    };
    let text = match serde_json::to_string_pretty(&app.config) {
        Ok(text) => text,
        Err(error) => {
            app.set_status(format!("Не удалось подготовить экспорт: {error}"), true);
            return;
        }
    };
    match std::fs::write(&path, text) {
        Ok(()) => app.set_status(
            format!("Настройки экспортированы: {}", path.display()),
            false,
        ),
        Err(error) => app.set_status(format!("Не удалось записать файл: {error}"), true),
    }
}

fn backup_config_file() -> Result<Option<PathBuf>, String> {
    crate::config::backup_copy(&Config::path(), crate::config::CONFIG_BACKUP_KEEP)
        .map_err(|error| format!("Не удалось сохранить резервную копию config.json: {error}"))
}

fn open_backup_folder(app: &mut App) {
    let path = Config::path();
    let folder = path.parent().map(PathBuf::from).unwrap_or_default();
    match std::process::Command::new("explorer.exe")
        .arg(&folder)
        .spawn()
    {
        Ok(_) => app.set_status(format!("Открыта папка {}", folder.display()), false),
        Err(error) => app.set_status(format!("Не удалось открыть папку: {error}"), true),
    }
}

fn open_backups(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let path = Config::path();
    let backups = crate::config::list_backups(&path);
    if backups.is_empty() {
        app.set_status(
            "Резервных копий пока нет. Они создаются перед импортом, сбросом и восстановлением.",
            false,
        );
    }
    let items: Vec<String> = backups
        .iter()
        .map(|backup| {
            let name = backup
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!(
                "{}  ·  {}",
                win32::format_local_timestamp(backup.stamp_ms),
                name
            )
        })
        .collect();
    let selected = tray::show_backup_menu(app.settings, &items);
    match selected {
        0 => {}
        tray::MENU_BACKUP_FOLDER => open_backup_folder(app),
        id if id as usize <= backups.len() => restore_backup(app, &backups[id as usize - 1]),
        _ => {}
    }
}

fn restore_backup(app: &mut App, backup: &crate::config::Backup) {
    let text = match std::fs::read_to_string(&backup.path) {
        Ok(text) => text,
        Err(error) => {
            app.set_status(
                format!(
                    "Не удалось прочитать копию {}: {error}",
                    backup.path.display()
                ),
                true,
            );
            return;
        }
    };
    let replacement = match Config::parse_import(&text) {
        Ok(config) => config,
        Err(error) => {
            app.set_status(
                format!("Копия повреждена и не восстановлена: {error:#}"),
                true,
            );
            return;
        }
    };
    let text = win32::to_wide(&format!(
        "Восстановить настройки из копии от {}?\n\nТекущий config.json будет сохранён в новую резервную копию. История исправлений не изменится.",
        win32::format_local_timestamp(backup.stamp_ms)
    ));
    let caption = win32::to_wide("MyKeySwitch");
    let answer = unsafe {
        MessageBoxW(
            app.settings,
            text.as_ptr(),
            caption.as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        )
    };
    if answer != IDYES {
        return;
    }
    replace_config(
        app,
        replacement,
        "Настройки восстановлены из резервной копии.",
    );
}

fn replace_config(app: &mut App, replacement: Config, action: &str) {
    let backup = match backup_config_file() {
        Ok(backup) => backup,
        Err(error) => {
            app.set_status(error, true);
            return;
        }
    };
    if let Err(error) = replacement.save_to_path(&Config::path()) {
        app.set_status(format!("Не удалось сохранить настройки: {error:#}"), true);
        return;
    }
    app.config = replacement;
    reset_snippet_editor(app);
    app.reregister_hotkeys();
    app.apply_theme();
    app.sync_autocorrect();
    app.update_tray(true);
    if !app.hotkey_errors.is_empty() {
        app.report_hotkey_errors();
    } else {
        let message = match backup {
            Some(path) => format!("{action} Прежний config.json сохранён: {}", path.display()),
            None => action.to_string(),
        };
        app.set_status(message, false);
    }
    if !app.settings.is_null() {
        refresh(app);
    }
}

fn import_config(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let Some(path) = choose_config_import_path(app.settings) else {
        return;
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            app.set_status(format!("Не удалось прочитать файл: {error}"), true);
            return;
        }
    };
    let replacement = match Config::parse_import(&text) {
        Ok(config) => config,
        Err(error) => {
            app.set_status(format!("Импорт отклонён: {error:#}"), true);
            return;
        }
    };
    replace_config(app, replacement, "Настройки импортированы.");
}

fn reset_config(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let text = win32::to_wide(
        "Сбросить все настройки MyKeySwitch?\n\nТекущий config.json будет сохранён в резервную копию. История исправлений не удаляется.",
    );
    let caption = win32::to_wide("MyKeySwitch");
    let answer = unsafe {
        MessageBoxW(
            app.settings,
            text.as_ptr(),
            caption.as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        )
    };
    if answer != IDYES {
        return;
    }
    replace_config(
        app,
        Config::default(),
        "Настройки сброшены к значениям по умолчанию.",
    );
}

fn open_log(app: &mut App) {
    let path = crate::log::log_path();
    if !path.exists() {
        crate::log::info("log opened from settings");
    }
    match std::process::Command::new("notepad.exe").arg(&path).spawn() {
        Ok(_) => app.set_status(format!("Открыт {}", path.display()), false),
        Err(error) => app.set_status(format!("Не удалось открыть журнал: {error}"), true),
    }
}

fn diagnostics_text(app: &App) -> String {
    let mut lines = Vec::new();
    lines.push(format!("MyKeySwitch {}", env!("CARGO_PKG_VERSION")));
    lines.push(format!("Раскладок Windows: {}", app.layouts.len()));
    for layout in &app.layouts {
        lines.push(format!(
            "  - {} — {} (langid 0x{:04X}, язык/страна: {})",
            layout.klid,
            layout.name,
            layout.langid,
            layout.country.as_deref().unwrap_or("?")
        ));
    }
    lines.push(format!(
        "Автозапуск: {}",
        if autostart::is_enabled() {
            "включён"
        } else {
            "выключен"
        }
    ));
    lines.push(format!(
        "Автокоррекция: {}",
        if app.config.autocorrect.enabled {
            "включена"
        } else {
            "выключена"
        }
    ));
    lines.push(format!(
        "Перехват клавиатуры: {}",
        if crate::input::is_running() {
            "работает"
        } else {
            "не установлен"
        }
    ));
    lines.push(format!("История исправлений: записей {}", history::count()));
    lines.push(format!("config.json: {}", Config::path().display()));
    lines.push(format!("Журнал: {}", crate::log::log_path().display()));
    if app.hotkey_errors.is_empty() {
        lines.push("Ошибки регистрации сочетаний: нет".to_string());
    } else {
        for (klid, error) in &app.hotkey_errors {
            lines.push(format!("Ошибка сочетания {klid}: {error}"));
        }
    }
    lines.join("\n")
}

fn copy_diagnostics(app: &mut App) {
    let text = diagnostics_text(app);
    if crate::selection::write_clipboard_text(&text) {
        app.set_status("Диагностика скопирована в буфер обмена.", false);
    } else {
        app.set_status("Не удалось скопировать диагностику в буфер обмена.", true);
    }
}

fn begin_action_capture(app: &mut App, action: ActionKey) {
    app.begin_action_capture(action);
}

pub fn on_show(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    app.refresh_layouts();
    if app.current_klid.is_some() {
        app.selected_klid = app.current_klid.clone();
    }
    app.report_hotkey_errors();
    refresh(app);
    unsafe {
        let id = match app.settings_page {
            PAGE_EXCEPTIONS => LIST_PROCESSES,
            PAGE_DATA => LIST_DATA,
            PAGE_AUTOCORRECT => CHK_EARLY,
            PAGE_MORE => BTN_THEME,
            PAGE_GUIDE => BTN_OPEN_GUIDE,
            _ => LIST_ID,
        };
        let control = GetDlgItem(app.settings, id);
        if !control.is_null() {
            SetFocus(control);
        }
    }
}

/// Capture the settings window position, size, maximized state, active tab and
/// data mode, then save only when something changed. Called when the window
/// hides and on exit.
pub fn persist_ui_state(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let minimized = unsafe { IsIconic(hwnd) } != 0;
    let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    let placement_ok = unsafe { GetWindowPlacement(hwnd, &mut placement) } != 0;
    let maximized = if minimized {
        placement_ok && (placement.flags & WPF_RESTORETOMAXIMIZED) != 0
    } else {
        unsafe { IsZoomed(hwnd) != 0 }
    };
    if !minimized {
        let dpi = unsafe { win32::dpi_for_window(hwnd) };
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        if !maximized
            && unsafe { GetWindowRect(hwnd, &mut rect) } != 0
            && (app.config.interface.window_x != Some(rect.left)
                || app.config.interface.window_y != Some(rect.top))
        {
            app.config.interface.window_x = Some(rect.left);
            app.config.interface.window_y = Some(rect.top);
            app.ui_state_dirty = true;
        }
        let (outer_width, outer_height) = if maximized && placement_ok {
            (
                Some(placement.rcNormalPosition.right - placement.rcNormalPosition.left),
                Some(placement.rcNormalPosition.bottom - placement.rcNormalPosition.top),
            )
        } else {
            (None, None)
        };
        let mut client: RECT = unsafe { std::mem::zeroed() };
        let client_size = if let (Some(width), Some(height)) = (outer_width, outer_height) {
            let (frame_width, frame_height) = window_frame_size(dpi);
            ((width - frame_width).max(1), (height - frame_height).max(1))
        } else if !maximized && unsafe { GetClientRect(hwnd, &mut client) } != 0 {
            (client.right, client.bottom)
        } else {
            (0, 0)
        };
        if client_size.0 > 0 && client_size.1 > 0 {
            let width = px_to_logical(client_size.0, dpi).clamp(MIN_CLIENT_WIDTH, MAX_CLIENT_WIDTH);
            let height =
                px_to_logical(client_size.1, dpi).clamp(MIN_CLIENT_HEIGHT, MAX_CLIENT_HEIGHT);
            if app.config.interface.window_width != Some(width)
                || app.config.interface.window_height != Some(height)
            {
                app.config.interface.window_width = Some(width);
                app.config.interface.window_height = Some(height);
                app.ui_state_dirty = true;
            }
        }
    }
    if app.config.interface.window_maximized != maximized {
        app.config.interface.window_maximized = maximized;
        app.ui_state_dirty = true;
    }
    let tab = page_key(app.settings_page).to_string();
    if app.config.interface.settings_tab != tab {
        app.config.interface.settings_tab = tab;
        app.ui_state_dirty = true;
    }
    let mode = data_mode_key(app.settings_data_mode).to_string();
    if app.config.interface.data_mode != mode {
        app.config.interface.data_mode = mode;
        app.ui_state_dirty = true;
    }
    if !app.ui_state_dirty {
        return;
    }
    match app.config.save() {
        Ok(()) => {
            app.ui_state_dirty = false;
        }
        Err(error) => {
            crate::log::error(&format!("ui state save failed: {error:#}"));
            app.set_status(
                format!("Не удалось сохранить положение и размер окна: {error:#}"),
                true,
            );
        }
    }
}

pub fn refresh(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let list = unsafe { GetDlgItem(hwnd, LIST_ID) };
    if list.is_null() {
        return;
    }

    let previous = app.selected_klid.clone();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(list, LB_RESETCONTENT, 0, 0);
    }
    for (index, layout) in app.layouts.iter().enumerate() {
        let text = win32::to_wide(&layout.name);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_ADDSTRING,
                0,
                text.as_ptr() as isize,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_SETITEMDATA,
                index,
                index as isize,
            );
        }
    }

    let preferred = previous
        .as_ref()
        .and_then(|klid| app.layouts.iter().position(|layout| &layout.klid == klid))
        .or_else(|| {
            app.current_klid
                .as_ref()
                .and_then(|klid| app.layouts.iter().position(|layout| &layout.klid == klid))
        });
    if let Some(index) = preferred {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(list, LB_SETCURSEL, index, 0);
        }
        app.selected_klid = Some(app.layouts[index].klid.clone());
    } else {
        app.selected_klid = None;
    }

    update_buttons(app);
    refresh_page(app);
    unsafe {
        win32::invalidate(list);
        win32::invalidate(hwnd);
    }
}

pub fn update_capture_ui(app: &mut App) {
    update_buttons(app);
    if !app.settings.is_null() {
        unsafe {
            win32::invalidate(app.settings);
        }
    }
}

fn update_buttons(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let hwnd = app.settings;
    let list = unsafe { GetDlgItem(hwnd, LIST_ID) };
    let assign = unsafe { GetDlgItem(hwnd, BTN_ASSIGN) };
    let reset = unsafe { GetDlgItem(hwnd, BTN_RESET) };
    let refresh = unsafe { GetDlgItem(hwnd, BTN_REFRESH) };
    let checkbox = unsafe { GetDlgItem(hwnd, CHK_AUTOSTART) };
    let autocorrect = unsafe { GetDlgItem(hwnd, CHK_AUTOCORRECT) };
    let capture = app.capture_active;
    let has_selection = app.selected_klid.is_some();
    let has_hotkey = app.selected_hotkey().is_some();
    let has_data_selection = selected_data_index(app).is_some();
    let data_mode = app.settings_data_mode;

    unsafe {
        let controls = [
            list,
            assign,
            reset,
            refresh,
            checkbox,
            autocorrect,
            GetDlgItem(hwnd, CHK_EARLY),
            GetDlgItem(hwnd, CHK_TYPOS),
            GetDlgItem(hwnd, CHK_DOUBLE_CAPS),
            GetDlgItem(hwnd, CHK_TELEGRAM),
            GetDlgItem(hwnd, CHK_CONTEXT),
            GetDlgItem(hwnd, CHK_DOUBLE_SHIFT),
            GetDlgItem(hwnd, CHK_BOTH_SHIFT),
            GetDlgItem(hwnd, CHK_NOTIFY),
            GetDlgItem(hwnd, CHK_SOUND),
            GetDlgItem(hwnd, CHK_HISTORY),
            GetDlgItem(hwnd, EDIT_PAUSE),
            GetDlgItem(hwnd, EDIT_UNDO),
            GetDlgItem(hwnd, BTN_SINGLE_SHIFT),
            GetDlgItem(hwnd, BTN_SINGLE_CTRL),
            GetDlgItem(hwnd, BTN_MANUAL_KEY),
            GetDlgItem(hwnd, BTN_UNDO_KEY),
            GetDlgItem(hwnd, BTN_SUSPEND_KEY),
            GetDlgItem(hwnd, BTN_SEL_LAYOUT_KEY),
            GetDlgItem(hwnd, BTN_SEL_CASE_KEY),
            GetDlgItem(hwnd, BTN_SEL_TRANSLIT_KEY),
            GetDlgItem(hwnd, EDIT_EXCEPTION_WORDS),
            GetDlgItem(hwnd, LIST_PROCESSES),
            GetDlgItem(hwnd, BTN_ADD_PROCESS),
            GetDlgItem(hwnd, BTN_REFRESH_PROCESSES),
            GetDlgItem(hwnd, BTN_CLEAR_HISTORY),
            GetDlgItem(hwnd, BTN_CLEAR_RULES),
            GetDlgItem(hwnd, BTN_THEME),
            GetDlgItem(hwnd, BTN_TRAY),
            GetDlgItem(hwnd, BTN_CHECK_UPDATES),
            GetDlgItem(hwnd, CHK_UPDATES),
            GetDlgItem(hwnd, CHK_INSTALL_ON_EXIT),
            GetDlgItem(hwnd, BTN_OPEN_DATA),
            GetDlgItem(hwnd, BTN_OPEN_CONFIG),
            GetDlgItem(hwnd, LIST_DATA),
            GetDlgItem(hwnd, BTN_DATA_HISTORY),
            GetDlgItem(hwnd, BTN_DATA_RULES),
            GetDlgItem(hwnd, BTN_DATA_WORDS),
            GetDlgItem(hwnd, BTN_DATA_SNIPPETS),
            GetDlgItem(hwnd, BTN_DATA_DELETE),
            GetDlgItem(hwnd, BTN_DATA_ACTION),
            GetDlgItem(hwnd, BTN_DATA_ADD),
            GetDlgItem(hwnd, BTN_SNIPPET_ADD),
            GetDlgItem(hwnd, BTN_SNIPPET_NEW),
            GetDlgItem(hwnd, CHK_SNIPPET_ENABLED),
            GetDlgItem(hwnd, EDIT_DATA_WORD),
            GetDlgItem(hwnd, EDIT_SNIPPET_TRIGGER),
            GetDlgItem(hwnd, EDIT_SNIPPET_TEXT),
            GetDlgItem(hwnd, BTN_EXPORT_CONFIG),
            GetDlgItem(hwnd, BTN_IMPORT_CONFIG),
            GetDlgItem(hwnd, BTN_RESET_CONFIG),
            GetDlgItem(hwnd, BTN_OPEN_LOG),
            GetDlgItem(hwnd, BTN_COPY_DIAG),
            GetDlgItem(hwnd, BTN_BACKUPS),
            GetDlgItem(hwnd, BTN_OPEN_GUIDE),
            GetDlgItem(hwnd, BTN_OPEN_GUIDE_FOLDER),
            GetDlgItem(hwnd, EDIT_DATA_SEARCH),
            GetDlgItem(hwnd, EDIT_HISTORY_LIMIT),
            GetDlgItem(hwnd, BTN_HISTORY_LIMIT),
        ];
        for control in controls {
            if !control.is_null() {
                EnableWindow(control, if capture { 0 } else { 1 });
                win32::invalidate(control);
            }
        }
        let data_delete = GetDlgItem(hwnd, BTN_DATA_DELETE);
        if !data_delete.is_null() {
            EnableWindow(
                data_delete,
                if has_data_selection && !capture { 1 } else { 0 },
            );
        }
        let data_action = GetDlgItem(hwnd, BTN_DATA_ACTION);
        if !data_action.is_null() {
            EnableWindow(
                data_action,
                if data_mode == DATA_HISTORY && has_data_selection && !capture {
                    1
                } else {
                    0
                },
            );
        }
        let data_add = GetDlgItem(hwnd, BTN_DATA_ADD);
        if !data_add.is_null() {
            EnableWindow(
                data_add,
                if data_mode == DATA_WORDS && !capture {
                    1
                } else {
                    0
                },
            );
        }
        let snippet_add = GetDlgItem(hwnd, BTN_SNIPPET_ADD);
        if !snippet_add.is_null() {
            EnableWindow(
                snippet_add,
                if data_mode == DATA_SNIPPETS && !capture {
                    1
                } else {
                    0
                },
            );
        }
        let snippet_new = GetDlgItem(hwnd, BTN_SNIPPET_NEW);
        if !snippet_new.is_null() {
            EnableWindow(
                snippet_new,
                if data_mode == DATA_SNIPPETS && !capture {
                    1
                } else {
                    0
                },
            );
        }
        if !assign.is_null() {
            EnableWindow(assign, if has_selection && !capture { 1 } else { 0 });
            let text = win32::to_wide(if capture {
                "Нажмите сочетание…"
            } else {
                "Назначить сочетание…"
            });
            SetWindowTextW(assign, text.as_ptr());
            win32::invalidate(assign);
        }
        if !reset.is_null() {
            EnableWindow(
                reset,
                if has_selection && has_hotkey && !capture {
                    1
                } else {
                    0
                },
            );
        }
    }
}

fn sync_selection(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let list = unsafe { GetDlgItem(app.settings, LIST_ID) };
    if list.is_null() {
        return;
    }
    let selected = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(list, LB_GETCURSEL, 0, 0)
    };
    if selected >= 0 && (selected as usize) < app.layouts.len() {
        app.selected_klid = Some(app.layouts[selected as usize].klid.clone());
    } else {
        app.selected_klid = None;
    }
    update_buttons(app);
    unsafe {
        win32::invalidate(app.settings);
    }
}

fn toggle_autostart(app: &mut App) {
    if app.settings.is_null() {
        return;
    }
    let checkbox = unsafe { GetDlgItem(app.settings, CHK_AUTOSTART) };
    if checkbox.is_null() {
        return;
    }
    let enabled = !autostart::is_enabled();
    match autostart::set_enabled(enabled) {
        Ok(()) => {
            app.set_status(
                if enabled {
                    "Автозапуск включён."
                } else {
                    "Автозапуск выключен."
                },
                false,
            );
        }
        Err(error) => {
            app.set_status(format!("Не удалось изменить автозапуск: {error:#}"), true);
        }
    }
    unsafe {
        win32::invalidate(checkbox);
    }
}

fn paint(app: &mut App, hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(hwnd, &mut client);
        theme::fill(hdc, &client, theme::window_bg());

        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let m = metrics(dpi, client.bottom.max(s(MIN_CLIENT_HEIGHT)));
        let text_right = client.right - m.margin;

        // Separator under the custom tab bar.
        let separator = RECT {
            left: m.margin,
            top: s(TAB_SEPARATOR_TOP),
            right: text_right,
            bottom: s(TAB_SEPARATOR_TOP + 1),
        };
        theme::fill(hdc, &separator, theme::border_soft());

        match app.settings_page {
            PAGE_AUTOCORRECT => paint_autocorrect(app, hdc, &m, text_right),
            PAGE_EXCEPTIONS => paint_exceptions(app, hdc, &m, text_right),
            PAGE_MORE => paint_more(app, hdc, &m, text_right),
            PAGE_DATA => paint_data(app, hdc, &m, text_right),
            PAGE_GUIDE => paint_guide(app, hdc, &m, text_right),
            _ => paint_layouts(app, hdc, &m, &client),
        }

        let status_color = if app.status_error {
            theme::error()
        } else if app.capture_active {
            theme::accent_light()
        } else {
            theme::text_muted()
        };
        let status_top = if app.settings_page == PAGE_EXCEPTIONS {
            m.exceptions_status_top
        } else {
            m.status_top
        };
        let status = RECT {
            left: m.margin,
            top: status_top,
            right: text_right,
            bottom: status_top + s(24),
        };
        let mut status_text = status;
        if app.status_error || app.capture_active {
            let (background, border) = if app.status_error {
                (theme::error_soft(), theme::error_border())
            } else {
                (theme::accent_soft(), theme::accent_soft_border())
            };
            theme::round_rect(hdc, &status, s(14), background, border);
            status_text.left += s(10);
            status_text.right -= s(10);
        }
        win32::draw_text(
            hdc,
            &app.status,
            status_text,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            status_color,
        );

        if app.settings_page != PAGE_EXCEPTIONS {
            let footer = RECT {
                left: m.margin,
                top: m.footer_top,
                right: text_right,
                bottom: m.footer_top + s(18),
            };
            let autocorrect_state = if !app.config.autocorrect.enabled {
                "автокоррекция выключена"
            } else if crate::input::suspended() {
                "автокоррекция на паузе"
            } else if !crate::input::is_running() {
                "перехват клавиатуры не установлен"
            } else {
                "автокоррекция включена"
            };
            win32::draw_text(
                hdc,
                &format!(
                    "{autocorrect_state} · исправлено слов: {} · история: {} · закрытие окна скрывает в трей",
                    crate::input::corrected_words(),
                    history::count()
                ),
                footer,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.small_font,
                if !app.config.autocorrect.enabled {
                    theme::text_dim()
                } else if !crate::input::is_running() {
                    theme::error()
                } else {
                    theme::text_muted()
                },
            );

            let hint = RECT {
                left: m.margin,
                top: m.hint_top,
                right: text_right,
                bottom: m.hint_top + s(20),
            };
            win32::draw_text(
                hdc,
                "Windows 11: если значок скрыт, закрепите MyKeySwitch в параметрах панели задач.",
                hint,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.small_font,
                theme::text_dim(),
            );
        }

        let _ = EndPaint(hwnd, &ps);
    }
}

fn paint_layouts(app: &App, hdc: HDC, m: &LayoutMetrics, client: &RECT) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let right = client.right - m.margin;
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        win32::draw_text(
            hdc,
            "Раскладки клавиатуры",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.heading_font,
            theme::text(),
        );
        header.top = s(104);
        header.bottom = s(126);
        let migrated = app.config.migrated_from_v1 && !app.config.autocorrect.enabled;
        let subtitle = if app.layouts.is_empty() {
            "Раскладки Windows не найдены. Нажмите «Обновить список».".to_string()
        } else if migrated {
            "После обновления автокоррекция выключена. Включите её на вкладке «Автокоррекция»."
                .to_string()
        } else {
            format!(
                "Раскладок Windows: {}. Выберите раскладку и назначьте ей сочетание клавиш.",
                app.layouts.len()
            )
        };
        win32::draw_text(
            hdc,
            &subtitle,
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            if migrated {
                theme::accent_light()
            } else {
                theme::text_muted()
            },
        );
        let panel = RECT {
            left: m.margin,
            top: m.list_top,
            right,
            bottom: m.list_top + m.list_height,
        };
        theme::round_rect(hdc, &panel, s(20), theme::surface(), theme::border());
    }
}

fn paint_autocorrect(app: &App, hdc: HDC, m: &LayoutMetrics, right: i32) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        win32::draw_text(
            hdc,
            "Автокоррекция",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.heading_font,
            theme::text(),
        );
        header.top = s(104);
        header.bottom = s(126);
        win32::draw_text(
            hdc,
            "Pause — исправить слово, двойное нажатие — запомнить правило, Ctrl+Alt+Z — отмена.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );

        let card = RECT {
            left: m.margin - s(8),
            top: s(124),
            right: right + s(8),
            bottom: s(506),
        };
        theme::round_rect(hdc, &card, s(20), theme::surface(), theme::border());

        let label = |text: &str, left: i32, top: i32, width: i32| {
            let rect = RECT {
                left,
                top,
                right: left + width,
                bottom: top + s(22),
            };
            win32::draw_text(
                hdc,
                text,
                rect,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                app.body_font,
                theme::text_muted(),
            );
        };
        label("Пауза, мс", m.margin, s(262), s(110));
        label("Отмена, мс", s(250), s(262), s(120));
        label(
            "Клавиши действий (нажмите, чтобы переназначить):",
            m.margin,
            s(330),
            right - m.margin,
        );
        label(
            "Исключения — слова через запятую:",
            m.margin,
            s(422),
            right - m.margin,
        );
    }
}

fn paint_exceptions(app: &App, hdc: HDC, m: &LayoutMetrics, right: i32) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        win32::draw_text(
            hdc,
            "Исключения по процессам",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.heading_font,
            theme::text(),
        );
        header.top = s(108);
        header.bottom = s(126);
        win32::draw_text(
            hdc,
            "Выключите переключатель у игры, IDE или любого приложения, где автокоррекция не нужна.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );
        header.top = s(128);
        header.bottom = s(146);
        win32::draw_text(
            hdc,
            "Добавить программу вручную можно через проводник. Настройки применяются сразу.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );

        let running = app
            .exception_processes
            .iter()
            .filter(|process| process.running)
            .count();
        let count = RECT {
            left: m.margin,
            top: m.exceptions_count_top,
            right,
            bottom: m.exceptions_count_top + s(20),
        };
        win32::draw_text(
            hdc,
            &format!("Процессов с окнами: {running}"),
            count,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.small_font,
            theme::text_dim(),
        );
    }
}

fn paint_more(app: &App, hdc: HDC, m: &LayoutMetrics, right: i32) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        win32::draw_text(
            hdc,
            "Интерфейс и обновления",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.heading_font,
            theme::text(),
        );
        header.top = s(104);
        header.bottom = s(126);
        win32::draw_text(
            hdc,
            "Тема, трей, обновления, резервные копии и диагностика. Настройки сохраняются автоматически.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );

        let card = RECT {
            left: m.margin - s(8),
            top: s(124),
            right: right + s(8),
            bottom: s(372),
        };
        theme::round_rect(hdc, &card, s(20), theme::surface(), theme::border());
        let divider = RECT {
            left: m.margin,
            top: s(245),
            right,
            bottom: s(245) + 1,
        };
        theme::fill(hdc, &divider, theme::border_soft());

        let label = |text: &str, top: i32| {
            let rect = RECT {
                left: m.margin,
                top: s(top),
                right,
                bottom: s(top) + s(22),
            };
            win32::draw_text(
                hdc,
                text,
                rect,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.body_font,
                theme::text_muted(),
            );
        };
        label(&format!("Репозиторий обновлений: {UPDATE_REPO}"), 378);
        label(
            "Проверка идёт в фоне; установщик скачивается и проверяется по SHA-256.",
            404,
        );
        label(
            "История исправлений хранится локально в %LOCALAPPDATA%\\MyKeySwitch.",
            430,
        );
        label(
            "Экспорт, импорт и сброс сохраняют резервную копию текущего config.json.",
            456,
        );
        label(
            "Журнал: %LOCALAPPDATA%\\MyKeySwitch\\logs\\MyKeySwitch.log",
            482,
        );
    }
}

fn paint_guide(app: &App, hdc: HDC, m: &LayoutMetrics, right: i32) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let grid = content_grid(right + m.margin, m.margin, dpi);
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        win32::draw_text(
            hdc,
            "Инструкция по использованию",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.heading_font,
            theme::text(),
        );
        header.top = s(104);
        header.bottom = s(126);
        win32::draw_text(
            hdc,
            "Краткая справка; полная инструкция с иллюстрациями — в PDF.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );

        let cards = guide_card_rects(&grid, dpi);
        for (index, card) in cards.iter().enumerate() {
            let (title, bullets) = &GUIDE_CARDS[index];
            theme::round_rect(hdc, card, s(20), theme::surface(), theme::border());
            let title_rect = RECT {
                left: card.left + s(12),
                top: card.top + s(9),
                right: card.right - s(12),
                bottom: card.top + s(31),
            };
            win32::draw_text(
                hdc,
                title,
                title_rect,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.bold_font,
                theme::text(),
            );
            for (bullet_index, bullet) in bullets.iter().enumerate() {
                let bullet_top =
                    card.top + s(GUIDE_BULLET_TOP + bullet_index as i32 * GUIDE_BULLET_STEP);
                let marker_center_x = card.left + s(17);
                let marker_center_y = bullet_top + s(10);
                let dot = s(5);
                let marker = RECT {
                    left: marker_center_x - dot / 2,
                    top: marker_center_y - dot / 2,
                    right: marker_center_x - dot / 2 + dot,
                    bottom: marker_center_y - dot / 2 + dot,
                };
                theme::ellipse(hdc, &marker, theme::accent_light(), theme::accent_light());
                let text_rect = RECT {
                    left: card.left + s(24),
                    top: bullet_top,
                    right: card.right - s(12),
                    bottom: bullet_top + s(GUIDE_BULLET_STEP),
                };
                win32::draw_text(
                    hdc,
                    bullet,
                    text_rect,
                    DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX,
                    app.body_font,
                    theme::text_muted(),
                );
            }
        }
    }
}

fn paint_data(app: &App, hdc: HDC, m: &LayoutMetrics, right: i32) {
    unsafe {
        let dpi = app.dpi;
        let s = |value: i32| win32::scale(value, dpi);
        let mut header = RECT {
            left: m.margin,
            top: s(78),
            right,
            bottom: s(104),
        };
        let (title, subtitle) = match app.settings_data_mode {
            DATA_HISTORY => (
                "История исправлений",
                "Поиск по «было» или «стало»; показаны до 500 последних совпадений. Лимит хранения — 100–10 000 записей.",
            ),
            DATA_RULES => (
                "Правила раскладки",
                "Запомненные двойным нажатием клавиши исправления. Выберите строку и нажмите «Удалить».",
            ),
            DATA_WORDS => (
                "Свои слова",
                "Слова, которые автокоррекция считает известными. Введите слово и нажмите «Добавить слово».",
            ),
            DATA_SNIPPETS => (
                "Сниппеты",
                "Триггер → текст. {date}, {date:ФОРМАТ}, {time}, {datetime}, {clipboard}; {{ }} — литералы.",
            ),
            _ => (
                "История исправлений",
                "Поиск по «было» или «стало»; показаны до 500 последних совпадений. Лимит хранения — 100–10 000 записей.",
            ),
        };
        win32::draw_text(
            hdc,
            title,
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            app.heading_font,
            theme::text(),
        );
        header.top = s(104);
        header.bottom = s(126);
        win32::draw_text(
            hdc,
            subtitle,
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );
        {
            let grid = content_grid(right + m.margin, m.margin, dpi);
            let list_top = if app.settings_data_mode == DATA_SNIPPETS {
                s(308)
            } else {
                s(208)
            };
            let extra = m.status_top - s(512);
            let list_bottom = s(446) + extra;
            let card = RECT {
                left: grid.x1,
                top: list_top - 1,
                right: grid.right,
                bottom: list_bottom + 1,
            };
            theme::round_rect(hdc, &card, s(20), theme::surface(), theme::border());
        }
        if app.settings_data_mode == DATA_HISTORY {
            let grid = content_grid(right + m.margin, m.margin, dpi);
            let placements = data_page_placements(&grid, dpi, app.settings_data_mode, m.status_top);
            let search = placements
                .iter()
                .find(|placement| placement.id == EDIT_DATA_SEARCH);
            let limit = placements
                .iter()
                .find(|placement| placement.id == EDIT_HISTORY_LIMIT);
            if let (Some(search), Some(limit)) = (search, limit) {
                let search_label = RECT {
                    left: m.margin,
                    top: s(176),
                    right: search.left - s(4),
                    bottom: s(200),
                };
                win32::draw_text(
                    hdc,
                    "Поиск:",
                    search_label,
                    DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    app.small_font,
                    theme::text_muted(),
                );
                let limit_label = RECT {
                    left: limit.left - s(52),
                    top: s(176),
                    right: limit.left - s(8),
                    bottom: s(200),
                };
                win32::draw_text(
                    hdc,
                    "Лимит:",
                    limit_label,
                    DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    app.small_font,
                    theme::text_muted(),
                );
            }
        }
        if app.settings_data_mode == DATA_SNIPPETS {
            let grid = content_grid(right + m.margin, m.margin, dpi);
            let placements = data_page_placements(&grid, dpi, app.settings_data_mode, m.status_top);
            let trigger = placements
                .iter()
                .find(|placement| placement.id == EDIT_SNIPPET_TRIGGER);
            let text = placements
                .iter()
                .find(|placement| placement.id == EDIT_SNIPPET_TEXT);
            if let (Some(trigger), Some(text)) = (trigger, text) {
                let trigger_label = RECT {
                    left: m.margin,
                    top: s(172),
                    right: trigger.left - s(4),
                    bottom: s(200),
                };
                win32::draw_text(
                    hdc,
                    "Триггер:",
                    trigger_label,
                    DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    app.small_font,
                    theme::text_muted(),
                );
                let text_label = RECT {
                    left: m.margin,
                    top: s(206),
                    right: text.left - s(4),
                    bottom: s(230),
                };
                win32::draw_text(
                    hdc,
                    "Текст:",
                    text_label,
                    DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    app.small_font,
                    theme::text_muted(),
                );
                let replacement = field_text(app.settings, EDIT_SNIPPET_TEXT);
                let preview = if replacement.trim().is_empty() {
                    "Предпросмотр: введите текст замены.".to_string()
                } else {
                    format!(
                        "Предпросмотр: {}",
                        snippets::preview(&replacement, &snippets::local_now())
                    )
                };
                let preview_rect = RECT {
                    left: m.margin,
                    top: s(280),
                    right,
                    bottom: s(302),
                };
                win32::draw_text(
                    hdc,
                    &preview,
                    preview_rect,
                    DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                    app.small_font,
                    theme::text_muted(),
                );
            }
        }
    }
}

fn draw_item(app: &mut App, dis: &DRAWITEMSTRUCT) -> bool {
    match dis.CtlType {
        ODT_LISTBOX => match dis.CtlID as i32 {
            LIST_ID => draw_list_item(app, dis),
            LIST_DATA => draw_data_item(app, dis),
            LIST_PROCESSES => draw_process_item(app, dis),
            _ => false,
        },
        ODT_BUTTON => {
            if is_tab(dis.CtlID as i32) {
                draw_tab(app, dis)
            } else if is_checkbox(dis.CtlID as i32) {
                draw_checkbox(app, dis)
            } else {
                draw_button(app, dis)
            }
        }
        _ => false,
    }
}

fn is_tab(id: i32) -> bool {
    matches!(
        id,
        TAB_LAYOUTS | TAB_AUTOCORRECT | TAB_EXCEPTIONS | TAB_DATA | TAB_MORE | TAB_GUIDE
    )
}

fn is_checkbox(id: i32) -> bool {
    matches!(
        id,
        CHK_AUTOSTART
            | CHK_AUTOCORRECT
            | CHK_EARLY
            | CHK_TYPOS
            | CHK_DOUBLE_CAPS
            | CHK_TELEGRAM
            | CHK_CONTEXT
            | CHK_DOUBLE_SHIFT
            | CHK_BOTH_SHIFT
            | CHK_NOTIFY
            | CHK_SOUND
            | CHK_HISTORY
            | CHK_UPDATES
            | CHK_INSTALL_ON_EXIT
            | CHK_SNIPPET_ENABLED
    )
}

fn draw_tab(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let id = dis.CtlID as i32;
    let selected = match id {
        TAB_LAYOUTS => app.settings_page == PAGE_LAYOUTS,
        TAB_AUTOCORRECT => app.settings_page == PAGE_AUTOCORRECT,
        TAB_EXCEPTIONS => app.settings_page == PAGE_EXCEPTIONS,
        TAB_DATA => app.settings_page == PAGE_DATA,
        TAB_MORE => app.settings_page == PAGE_MORE,
        TAB_GUIDE => app.settings_page == PAGE_GUIDE,
        _ => false,
    };
    let focused = dis.itemState & ODS_FOCUS != 0;
    let hovered = is_hovered(dis.hwndItem);
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let text = control_text(dis.hwndItem);
    let rect = dis.rcItem;
    let radius = (rect.bottom - rect.top).max(1);
    let (fill, border, color, font) = if selected {
        (
            theme::accent(),
            theme::accent(),
            theme::accent_text(),
            app.bold_font,
        )
    } else if hovered {
        (
            theme::surface_hover(),
            theme::border(),
            theme::text(),
            app.body_font,
        )
    } else {
        (
            theme::window_bg(),
            theme::window_bg(),
            theme::text_muted(),
            app.body_font,
        )
    };
    unsafe {
        theme::round_rect(dis.hDC, &rect, radius, fill, border);
        // Longer labels wrap to two lines inside the pill so they stay readable
        // at the minimum window width and higher DPI scales.
        let mut text_rect = rect;
        text_rect.left += s(6);
        text_rect.right -= s(6);
        let measured = text_rect;
        win32::draw_text(
            dis.hDC,
            &text,
            measured,
            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
            font,
            color,
        );
        let text_height = measured.bottom - measured.top;
        text_rect.top += ((rect.bottom - rect.top) - text_height).max(0) / 2;
        win32::draw_text(
            dis.hDC,
            &text,
            text_rect,
            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
            font,
            color,
        );
        if focused {
            let inset = s(4);
            let focus = RECT {
                left: rect.left + inset,
                top: rect.top + inset,
                right: rect.right - inset,
                bottom: rect.bottom - inset,
            };
            theme::round_outline(
                dis.hDC,
                &focus,
                (radius - inset * 2).max(s(4)),
                if selected {
                    theme::accent_text()
                } else {
                    theme::accent_light()
                },
            );
        }
    }
    true
}

fn row_pill(row: &RECT, dpi: u32) -> RECT {
    RECT {
        left: row.left + win32::scale(4, dpi),
        top: row.top + win32::scale(2, dpi),
        right: row.right - win32::scale(4, dpi),
        bottom: row.bottom - win32::scale(2, dpi),
    }
}

fn draw_list_item(app: &mut App, dis: &DRAWITEMSTRUCT) -> bool {
    if dis.CtlID != LIST_ID as u32 {
        return false;
    }
    if dis.itemID == u32::MAX {
        return true;
    }
    let index = dis.itemData;
    if index >= app.layouts.len() {
        return true;
    }
    let (klid, name, country) = {
        let layout = &app.layouts[index];
        (
            layout.klid.clone(),
            layout.name.clone(),
            layout.country.clone(),
        )
    };
    let selected = dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let hovered = list_hover_index(LIST_ID) == index as i32;
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let row = dis.rcItem;
    let pill = row_pill(&row, dpi);
    let text_color = if selected {
        theme::selection_text()
    } else {
        theme::text()
    };
    let muted = theme::text_muted();

    let icon_size = s(28);
    let dot_width = s(16);
    let flag_x = row.left + s(8) + dot_width;
    let middle = (row.top + row.bottom) / 2;
    let icon_y = middle - icon_size / 2;

    unsafe {
        theme::fill(dis.hDC, &row, theme::surface());
        if selected || hovered {
            let (fill, border) = if selected {
                (theme::selection_bg(), theme::selection_border())
            } else {
                (theme::surface_hover(), theme::border_soft())
            };
            theme::round_rect(dis.hDC, &pill, s(12), fill, border);
            if selected {
                let bar = RECT {
                    left: pill.left + s(3),
                    top: pill.top + s(8),
                    right: pill.left + s(6),
                    bottom: pill.bottom - s(8),
                };
                theme::round_rect(dis.hDC, &bar, s(3), theme::accent(), theme::accent());
            }
        }
        if !selected && index + 1 < app.layouts.len() {
            let line = RECT {
                left: row.left + s(14),
                top: row.bottom - 1,
                right: row.right - s(14),
                bottom: row.bottom,
            };
            theme::fill(dis.hDC, &line, theme::row_line());
        }
        let current = app.current_klid.as_deref() == Some(klid.as_str());
        if current {
            let dot_size = s(6);
            let center_x = row.left + s(8) + dot_width / 2;
            let dot = RECT {
                left: center_x - dot_size / 2,
                top: middle - dot_size / 2,
                right: center_x - dot_size / 2 + dot_size,
                bottom: middle - dot_size / 2 + dot_size,
            };
            theme::ellipse(dis.hDC, &dot, theme::accent_light(), theme::accent_light());
        }
        let icon = app.flag_icon(country.as_deref(), icon_size as u32);
        if !icon.is_null() {
            DrawIconEx(
                dis.hDC,
                flag_x,
                icon_y,
                icon,
                icon_size,
                icon_size,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }

        let hotkey = app.hotkey_text(&klid);
        let error = app.hotkey_errors.get(&klid).cloned();
        let capturing = app.capture_active && app.capture_target.as_deref() == Some(klid.as_str());
        let (hotkey_text, badge_style) = if capturing {
            ("нажмите…".to_string(), 1)
        } else if let Some(error) = &error {
            (format!("⚠ {}", error_short(error)), 2)
        } else if let Some(hotkey) = hotkey {
            (hotkey, 3)
        } else {
            ("не назначено".to_string(), 0)
        };
        let area_right = row.right - s(12);
        let badge_font = if badge_style == 0 {
            app.body_font
        } else {
            app.bold_font
        };
        let (measured_width, _) = win32::measure_text(dis.hDC, &hotkey_text, badge_font);
        let text_width = measured_width.min(s(160)).max(s(24));
        let mut name_left = flag_x + icon_size + s(10);
        if badge_style == 0 {
            let hotkey_left = area_right - text_width;
            let hotkey_rect = RECT {
                left: hotkey_left,
                top: row.top,
                right: area_right,
                bottom: row.bottom,
            };
            win32::draw_text(
                dis.hDC,
                &hotkey_text,
                hotkey_rect,
                DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.body_font,
                muted,
            );
            name_left = name_left.min(hotkey_left - s(8));
        } else {
            let badge_height = s(22);
            let badge_width = (text_width + s(16)).max(s(48));
            let badge = RECT {
                left: area_right - badge_width,
                top: middle - badge_height / 2,
                right: area_right,
                bottom: middle - badge_height / 2 + badge_height,
            };
            let (mut fill, mut border, mut color) = match badge_style {
                1 => (
                    theme::accent_soft(),
                    theme::accent_soft_border(),
                    theme::accent_light(),
                ),
                2 => (theme::error_soft(), theme::error_border(), theme::error()),
                _ => (
                    theme::chip_bg(),
                    theme::chip_border(),
                    theme::accent_light(),
                ),
            };
            if selected {
                fill = theme::surface();
                border = if badge_style == 2 {
                    theme::error_border()
                } else {
                    theme::selection_border()
                };
                color = if badge_style == 2 {
                    theme::error()
                } else {
                    theme::accent_light()
                };
            }
            theme::round_rect(dis.hDC, &badge, s(22), fill, border);
            let mut inner = badge;
            inner.left += s(8);
            inner.right -= s(8);
            win32::draw_text(
                dis.hDC,
                &hotkey_text,
                inner,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.bold_font,
                color,
            );
            name_left = name_left.min(badge.left - s(8));
        }
        let name_rect = RECT {
            left: name_left,
            top: row.top,
            right: (area_right).max(name_left + s(24)),
            bottom: row.bottom,
        };
        win32::draw_text(
            dis.hDC,
            &name,
            name_rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            if current {
                app.bold_font
            } else {
                app.body_font
            },
            text_color,
        );

        if focused {
            let inset = s(1);
            let focus = RECT {
                left: pill.left + inset,
                top: pill.top + inset,
                right: pill.right - inset,
                bottom: pill.bottom - inset,
            };
            theme::round_outline(dis.hDC, &focus, s(10), theme::accent_light());
        }
    }
    true
}

fn draw_data_item(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    if dis.CtlID != LIST_DATA as u32 {
        return false;
    }
    if dis.itemID == u32::MAX {
        return true;
    }
    let selected = dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let hovered = list_hover_index(LIST_DATA) == dis.itemID as i32;
    let row = dis.rcItem;
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let pill = row_pill(&row, dpi);
    let text = list_item_text(dis.hwndItem, dis.itemID);
    let count = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(dis.hwndItem, LB_GETCOUNT, 0, 0)
            as u32
    };
    unsafe {
        theme::fill(dis.hDC, &row, theme::surface());
        if selected || hovered {
            let (fill, border) = if selected {
                (theme::selection_bg(), theme::selection_border())
            } else {
                (theme::surface_hover(), theme::border_soft())
            };
            theme::round_rect(dis.hDC, &pill, s(12), fill, border);
            if selected {
                let bar = RECT {
                    left: pill.left + s(3),
                    top: pill.top + s(7),
                    right: pill.left + s(6),
                    bottom: pill.bottom - s(7),
                };
                theme::round_rect(dis.hDC, &bar, s(3), theme::accent(), theme::accent());
            }
        }
        if !selected && dis.itemID + 1 < count {
            let line = RECT {
                left: row.left + s(14),
                top: row.bottom - 1,
                right: row.right - s(14),
                bottom: row.bottom,
            };
            theme::fill(dis.hDC, &line, theme::row_line());
        }
        let text_rect = RECT {
            left: row.left + s(16),
            top: row.top,
            right: row.right - s(14),
            bottom: row.bottom,
        };
        win32::draw_text(
            dis.hDC,
            &text,
            text_rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            if selected {
                theme::selection_text()
            } else {
                theme::text()
            },
        );
        if focused {
            let inset = s(1);
            let focus = RECT {
                left: pill.left + inset,
                top: pill.top + inset,
                right: pill.right - inset,
                bottom: pill.bottom - inset,
            };
            theme::round_outline(dis.hDC, &focus, s(10), theme::accent_light());
        }
    }
    true
}

fn process_row_card(row: &RECT, dpi: u32) -> RECT {
    RECT {
        left: row.left + 1,
        top: row.top + win32::scale(2, dpi),
        right: row.right - 1,
        bottom: row.bottom - win32::scale(2, dpi),
    }
}

/// `row` here is the card rect returned by [`process_row_card`].
fn process_toggle_rect(row: &RECT, dpi: u32) -> RECT {
    let width = win32::scale(40, dpi);
    let height = win32::scale(20, dpi);
    let right = row.right - win32::scale(16, dpi);
    let top = (row.top + row.bottom - height) / 2;
    RECT {
        left: right - width,
        top,
        right,
        bottom: top + height,
    }
}

/// Only the painted switch column toggles on a single click; the trailing
/// gutter inside the row is not part of the switch hit area.
fn process_toggle_hit(row: &RECT, dpi: u32, x: i32) -> bool {
    let card = process_row_card(row, dpi);
    let toggle = process_toggle_rect(&card, dpi);
    x >= toggle.left && x < toggle.right
}

fn draw_process_item(app: &mut App, dis: &DRAWITEMSTRUCT) -> bool {
    if dis.CtlID != LIST_PROCESSES as u32 || dis.itemID == u32::MAX {
        return true;
    }
    let index = dis.itemData;
    let Some(entry) = app.exception_processes.get(index).cloned() else {
        return true;
    };
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let row = dis.rcItem;
    let card = process_row_card(&row, dpi);
    let hovered = list_hover_index(LIST_PROCESSES) == index as i32;
    let focused = dis.itemState & ODS_FOCUS != 0;

    unsafe {
        theme::fill(dis.hDC, &row, theme::window_bg());
        theme::round_rect(
            dis.hDC,
            &card,
            s(16),
            if hovered {
                theme::surface_hover()
            } else {
                theme::surface()
            },
            if focused {
                theme::accent_soft_border()
            } else if hovered {
                theme::border_strong()
            } else {
                theme::border_soft()
            },
        );
    }

    let icon_size = s(30);
    let icon_x = card.left + s(12);
    let icon_y = card.top + (card.bottom - card.top - icon_size) / 2;
    let icon = app.process_icons.icon_for(&entry.path);
    unsafe {
        if !icon.is_null() {
            DrawIconEx(
                dis.hDC,
                icon_x,
                icon_y,
                icon,
                icon_size,
                icon_size,
                0,
                null_mut(),
                DI_NORMAL,
            );
        } else {
            let tile = RECT {
                left: icon_x,
                top: icon_y,
                right: icon_x + icon_size,
                bottom: icon_y + icon_size,
            };
            theme::round_rect(dis.hDC, &tile, s(12), theme::accent(), theme::accent());
            let letter = entry
                .name
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().to_string())
                .unwrap_or_else(|| "?".to_string());
            win32::draw_text(
                dis.hDC,
                &letter,
                tile,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                app.bold_font,
                theme::accent_text(),
            );
        }
    }

    let toggle = process_toggle_rect(&card, dpi);
    let name_left = icon_x + icon_size + s(12);
    let text_right = toggle.left - s(12);
    let name_rect = RECT {
        left: name_left,
        top: card.top + s(7),
        right: text_right,
        bottom: card.top + s(28),
    };
    unsafe {
        win32::draw_text(
            dis.hDC,
            &entry.name,
            name_rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.bold_font,
            theme::text(),
        );
    }
    let path = if entry.running {
        entry.path.clone()
    } else {
        format!("{} · не запущено", entry.path)
    };
    let path_rect = RECT {
        left: name_left,
        top: card.top + s(27),
        right: text_right,
        bottom: card.bottom - s(5),
    };
    unsafe {
        win32::draw_text(
            dis.hDC,
            &path,
            path_rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.small_font,
            theme::text_dim(),
        );
    }

    let height = toggle.bottom - toggle.top;
    let inset = s(4);
    let knob_size = height - inset * 2;
    let knob_left = if entry.excepted {
        toggle.left + inset
    } else {
        toggle.right - inset - knob_size
    };
    let knob = RECT {
        left: knob_left,
        top: toggle.top + inset,
        right: knob_left + knob_size,
        bottom: toggle.bottom - inset,
    };
    let (track_fill, border, knob_color) = if entry.excepted {
        (
            theme::toggle_off_bg(),
            if hovered {
                theme::border_strong()
            } else {
                theme::toggle_border_off()
            },
            theme::toggle_thumb_off(),
        )
    } else {
        (
            theme::toggle_on(),
            theme::toggle_on(),
            theme::toggle_thumb_on(),
        )
    };
    unsafe {
        theme::round_rect(dis.hDC, &toggle, height, track_fill, border);
        theme::ellipse(dis.hDC, &knob, knob_color, knob_color);
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Danger,
    Mode,
}

fn is_mode_button(id: i32) -> bool {
    matches!(
        id,
        BTN_DATA_HISTORY | BTN_DATA_RULES | BTN_DATA_WORDS | BTN_DATA_SNIPPETS
    )
}

fn mode_button_active(app: &App, id: i32) -> bool {
    match id {
        BTN_DATA_HISTORY => app.settings_data_mode == DATA_HISTORY,
        BTN_DATA_RULES => app.settings_data_mode == DATA_RULES,
        BTN_DATA_WORDS => app.settings_data_mode == DATA_WORDS,
        BTN_DATA_SNIPPETS => app.settings_data_mode == DATA_SNIPPETS,
        _ => false,
    }
}

fn button_kind(id: i32) -> ButtonKind {
    match id {
        BTN_ASSIGN | BTN_ADD_PROCESS | BTN_DATA_ADD | BTN_SNIPPET_ADD | BTN_CHECK_UPDATES
        | BTN_OPEN_GUIDE => ButtonKind::Primary,
        BTN_DATA_DELETE | BTN_CLEAR_HISTORY | BTN_CLEAR_RULES | BTN_RESET_CONFIG => {
            ButtonKind::Danger
        }
        _ if is_mode_button(id) => ButtonKind::Mode,
        _ => ButtonKind::Secondary,
    }
}

fn control_background(app: &App, _id: i32) -> u32 {
    if matches!(app.settings_page, PAGE_AUTOCORRECT | PAGE_MORE) {
        theme::surface()
    } else {
        theme::window_bg()
    }
}

fn draw_button(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let id = dis.CtlID as i32;
    let enabled = dis.itemState & ODS_DISABLED == 0;
    let pressed = enabled && dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let hovered = enabled && is_hovered(dis.hwndItem);
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let kind = button_kind(id);
    let active_mode = is_mode_button(id) && mode_button_active(app, id);
    let (fill, border, text_color, font) = if !enabled {
        (
            theme::surface_alt(),
            theme::border_soft(),
            theme::text_disabled(),
            app.body_font,
        )
    } else {
        match kind {
            ButtonKind::Primary => {
                let fill = if pressed {
                    theme::accent_pressed()
                } else if hovered {
                    theme::accent_hover()
                } else {
                    theme::accent()
                };
                (fill, fill, theme::accent_text(), app.bold_font)
            }
            ButtonKind::Danger => {
                let fill = if pressed {
                    theme::error_pressed()
                } else if hovered {
                    theme::error_hover()
                } else {
                    theme::error_soft()
                };
                let border = if hovered || focused {
                    theme::error()
                } else {
                    theme::error_border()
                };
                (fill, border, theme::error(), app.body_font)
            }
            ButtonKind::Mode if active_mode => (
                theme::accent_soft(),
                theme::accent_soft_border(),
                theme::accent_light(),
                app.bold_font,
            ),
            ButtonKind::Mode => {
                let fill = if pressed {
                    theme::surface_pressed()
                } else if hovered {
                    theme::surface_hover()
                } else {
                    theme::surface_alt()
                };
                let border = if hovered || focused {
                    theme::border_strong()
                } else {
                    theme::border_soft()
                };
                (
                    fill,
                    border,
                    if hovered {
                        theme::text()
                    } else {
                        theme::text_muted()
                    },
                    app.body_font,
                )
            }
            _ => {
                let fill = if pressed {
                    theme::button_pressed()
                } else if hovered {
                    theme::button_hover()
                } else {
                    theme::button_bg()
                };
                let border = if focused {
                    theme::accent_light()
                } else if hovered {
                    theme::border_strong()
                } else {
                    theme::button_border()
                };
                (fill, border, theme::text(), app.body_font)
            }
        }
    };
    let text = control_text(dis.hwndItem);
    let radius = s(14);

    unsafe {
        theme::round_rect(dis.hDC, &dis.rcItem, radius, fill, border);
        let mut text_rect = dis.rcItem;
        text_rect.left += s(10);
        text_rect.right -= s(10);
        win32::draw_text(
            dis.hDC,
            &text,
            text_rect,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            font,
            text_color,
        );
        if focused && enabled {
            let inset = s(3);
            let focus = RECT {
                left: dis.rcItem.left + inset,
                top: dis.rcItem.top + inset,
                right: dis.rcItem.right - inset,
                bottom: dis.rcItem.bottom - inset,
            };
            let ring = match kind {
                ButtonKind::Primary => theme::accent_text(),
                ButtonKind::Danger => theme::error(),
                _ => theme::accent_light(),
            };
            theme::round_outline(dis.hDC, &focus, (radius - inset * 2).max(s(4)), ring);
        }
    }
    true
}

fn checkbox_checked(app: &App, id: i32) -> bool {
    match id {
        CHK_AUTOSTART => autostart::is_enabled(),
        CHK_AUTOCORRECT => app.config.autocorrect.enabled,
        CHK_EARLY => app.config.autocorrect.early_switch,
        CHK_TYPOS => app.config.autocorrect.correct_typos,
        CHK_DOUBLE_CAPS => app.config.autocorrect.fix_double_caps,
        CHK_TELEGRAM => app.config.autocorrect.telegram_at,
        CHK_CONTEXT => app.config.autocorrect.use_context,
        CHK_DOUBLE_SHIFT => app.config.autocorrect.double_shift,
        CHK_BOTH_SHIFT => app.config.autocorrect.both_shift_toggle,
        CHK_NOTIFY => app.config.notifications.enabled,
        CHK_SOUND => app.config.notifications.sound,
        CHK_HISTORY => app.config.history.enabled,
        CHK_UPDATES => app.config.updates.enabled,
        CHK_INSTALL_ON_EXIT => app.config.updates.install_on_exit,
        CHK_SNIPPET_ENABLED => app.snippet_enabled,
        _ => false,
    }
}

fn draw_checkbox(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let id = dis.CtlID as i32;
    let enabled = dis.itemState & ODS_DISABLED == 0;
    let pressed = enabled && dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let hovered = enabled && is_hovered(dis.hwndItem);
    let checked = checkbox_checked(app, id);
    let dpi = app.dpi;
    let s = |value: i32| win32::scale(value, dpi);
    let background = control_background(app, id);
    let row = dis.rcItem;
    let box_size = s(16);
    let radius = s(8);
    let left = row.left;
    let top = (row.top + row.bottom - box_size) / 2;
    let box_rect = RECT {
        left,
        top,
        right: left + box_size,
        bottom: top + box_size,
    };
    let text = control_text(dis.hwndItem);
    let text_left = left + box_size + s(9);

    unsafe {
        theme::fill(dis.hDC, &row, background);
        let (text_width, _) = win32::measure_text(dis.hDC, &text, app.body_font);
        if hovered {
            let highlight = RECT {
                left: row.left,
                top: row.top,
                right: (text_left + text_width + s(10)).min(row.right),
                bottom: row.bottom,
            };
            theme::round_rect(
                dis.hDC,
                &highlight,
                s(16),
                theme::surface_hover(),
                theme::surface_hover(),
            );
        }
        if checked {
            let (fill, border) = if !enabled {
                (theme::surface_alt(), theme::border_soft())
            } else if pressed {
                (theme::accent_pressed(), theme::accent_pressed())
            } else if hovered {
                (theme::accent_hover(), theme::accent_hover())
            } else {
                (theme::accent(), theme::accent())
            };
            theme::round_rect(dis.hDC, &box_rect, radius, fill, border);
            theme::checkmark(
                dis.hDC,
                left + box_size / 2,
                top + box_size / 2,
                box_size - s(6),
                if enabled {
                    theme::accent_text()
                } else {
                    theme::text_disabled()
                },
            );
        } else {
            let border = if !enabled {
                theme::border_soft()
            } else if pressed {
                theme::accent()
            } else if hovered {
                theme::accent_light()
            } else {
                theme::button_border()
            };
            theme::round_rect(dis.hDC, &box_rect, radius, theme::check_bg(), border);
        }

        let text_rect = RECT {
            left: text_left,
            top: row.top,
            right: row.right,
            bottom: row.bottom,
        };
        win32::draw_text(
            dis.hDC,
            &text,
            text_rect,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            if enabled {
                theme::text()
            } else {
                theme::text_disabled()
            },
        );
        if focused {
            let gap = s(2);
            let focus = RECT {
                left: box_rect.left - gap,
                top: box_rect.top - gap,
                right: box_rect.right + gap,
                bottom: box_rect.bottom + gap,
            };
            theme::round_outline(dis.hDC, &focus, radius + gap * 2, theme::accent_light());
        }
    }
    true
}

fn control_text(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..length as usize])
    }
}

fn error_short(error: &str) -> &str {
    if error.contains("занято") {
        "занято"
    } else if error.contains("F12") {
        "F12"
    } else {
        "ошибка"
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    if message == WM_GETMINMAXINFO {
        let info = &mut *(lparam as *mut MINMAXINFO);
        let dpi = win32::dpi_for_window(hwnd);
        let (width, height) = minimum_window_size(dpi);
        info.ptMinTrackSize.x = width;
        info.ptMinTrackSize.y = height;
        return 0;
    }

    let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if app_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let app = &mut *app_ptr;

    match message {
        WM_PAINT => {
            paint(app, hwnd);
            0
        }
        WM_SIZE => {
            if wparam as u32 != SIZE_MINIMIZED {
                layout_controls(hwnd, app);
                win32::invalidate(hwnd);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            if draw_item(app, dis) {
                1
            } else {
                0
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            if id == LIST_ID {
                match code {
                    LBN_SELCHANGE => sync_selection(app),
                    LBN_DBLCLK => app.begin_capture(),
                    _ => {}
                }
            } else if id == LIST_DATA {
                if code == LBN_SELCHANGE {
                    if app.settings_data_mode == DATA_SNIPPETS {
                        if let Some(index) = selected_data_index(app) {
                            if app.editing_snippet != Some(index) {
                                if confirm_discard_snippet_draft(app) {
                                    edit_snippet(app, index);
                                } else {
                                    restore_snippet_selection(app);
                                }
                            }
                        }
                    }
                    update_buttons(app);
                }
            } else if id == LIST_PROCESSES {
                // Rows are toggled by the list subclass and keyboard.
            } else if code == BN_CLICKED {
                match id {
                    TAB_LAYOUTS => switch_page(app, PAGE_LAYOUTS),
                    TAB_AUTOCORRECT => switch_page(app, PAGE_AUTOCORRECT),
                    TAB_EXCEPTIONS => switch_page(app, PAGE_EXCEPTIONS),
                    TAB_DATA => switch_page(app, PAGE_DATA),
                    TAB_MORE => switch_page(app, PAGE_MORE),
                    TAB_GUIDE => switch_page(app, PAGE_GUIDE),
                    BTN_ASSIGN => app.begin_capture(),
                    BTN_RESET => app.reset_selected_hotkey(),
                    BTN_REFRESH => app.reload_layouts(),
                    CHK_AUTOSTART => toggle_autostart(app),
                    CHK_AUTOCORRECT | CHK_EARLY | CHK_TYPOS | CHK_DOUBLE_CAPS | CHK_TELEGRAM
                    | CHK_CONTEXT | CHK_DOUBLE_SHIFT | CHK_BOTH_SHIFT | CHK_NOTIFY | CHK_SOUND
                    | CHK_HISTORY | CHK_UPDATES | CHK_INSTALL_ON_EXIT => {
                        toggle_config_checkbox(app, id)
                    }
                    BTN_SINGLE_SHIFT => cycle_single_shift(app),
                    BTN_SINGLE_CTRL => cycle_single_ctrl(app),
                    BTN_CLEAR_HISTORY => clear_history(app),
                    BTN_CLEAR_RULES => clear_rules(app),
                    BTN_THEME => cycle_theme(app),
                    BTN_TRAY => cycle_tray(app),
                    BTN_CHECK_UPDATES => app.check_updates(),
                    BTN_OPEN_DATA => open_data_folder(app),
                    BTN_OPEN_CONFIG => open_config(app),
                    BTN_ADD_PROCESS => add_process_from_explorer(app),
                    BTN_REFRESH_PROCESSES => reload_processes(app),
                    BTN_DATA_HISTORY => switch_data_mode(app, DATA_HISTORY),
                    BTN_DATA_RULES => switch_data_mode(app, DATA_RULES),
                    BTN_DATA_WORDS => switch_data_mode(app, DATA_WORDS),
                    BTN_DATA_SNIPPETS => switch_data_mode(app, DATA_SNIPPETS),
                    BTN_DATA_DELETE => delete_selected_data(app),
                    BTN_DATA_ACTION => add_history_to_exceptions(app),
                    BTN_DATA_ADD => add_custom_word(app),
                    BTN_SNIPPET_ADD => save_snippet(app),
                    BTN_SNIPPET_NEW => {
                        if confirm_discard_snippet_draft(app) {
                            reset_snippet_editor(app);
                            app.set_status("Новый сниппет: введите триггер и текст замены.", false);
                        }
                    }
                    CHK_SNIPPET_ENABLED => toggle_snippet_enabled(app),
                    BTN_EXPORT_CONFIG => export_config(app),
                    BTN_IMPORT_CONFIG => import_config(app),
                    BTN_RESET_CONFIG => reset_config(app),
                    BTN_OPEN_LOG => open_log(app),
                    BTN_COPY_DIAG => copy_diagnostics(app),
                    BTN_BACKUPS => open_backups(app),
                    BTN_OPEN_GUIDE => open_guide(app),
                    BTN_OPEN_GUIDE_FOLDER => open_guide_folder(app),
                    BTN_HISTORY_LIMIT => apply_history_limit(app),
                    BTN_MANUAL_KEY => begin_action_capture(app, ActionKey::Manual),
                    BTN_UNDO_KEY => begin_action_capture(app, ActionKey::Undo),
                    BTN_SUSPEND_KEY => begin_action_capture(app, ActionKey::Suspend),
                    BTN_SEL_LAYOUT_KEY => begin_action_capture(app, ActionKey::SelectionLayout),
                    BTN_SEL_CASE_KEY => begin_action_capture(app, ActionKey::SelectionCase),
                    BTN_SEL_TRANSLIT_KEY => begin_action_capture(app, ActionKey::SelectionTranslit),
                    _ => {}
                }
            } else if code == EN_CHANGE && id == EDIT_DATA_SEARCH {
                let query = field_text(hwnd, EDIT_DATA_SEARCH);
                if query != app.history_query {
                    app.history_query = query;
                    refresh_data_view(app);
                    let found = visible_history(app).len();
                    if app.history_query.trim().is_empty() {
                        app.set_status(
                            format!("История: показаны последние {found} записей."),
                            false,
                        );
                    } else {
                        app.set_status(
                            format!(
                                "Найдено записей: {found} (показаны последние {DATA_HISTORY_VISIBLE_LIMIT})."
                            ),
                            false,
                        );
                    }
                }
            } else if code == EN_CHANGE && matches!(id, EDIT_SNIPPET_TRIGGER | EDIT_SNIPPET_TEXT) {
                if !app.settings.is_null() {
                    unsafe {
                        win32::invalidate(app.settings);
                    }
                }
            } else if code == EN_KILLFOCUS
                && matches!(id, EDIT_PAUSE | EDIT_UNDO | EDIT_EXCEPTION_WORDS)
            {
                apply_text_edits(app);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let control = lparam as HWND;
            let id = if control.is_null() {
                0
            } else {
                unsafe { GetDlgCtrlID(control) }
            };
            // Disabled EDIT controls use WM_CTLCOLORSTATIC instead of
            // WM_CTLCOLOREDIT, but should keep their input background.
            if is_edit_id(id) {
                unsafe {
                    SetBkColor(hdc, theme::input_bg());
                    SetTextColor(hdc, theme::text_disabled());
                }
                return theme::input_brush() as isize;
            }
            let on_surface =
                matches!(app.settings_page, PAGE_AUTOCORRECT | PAGE_MORE) && !is_tab(id);
            unsafe {
                SetBkColor(
                    hdc,
                    if on_surface {
                        theme::surface()
                    } else {
                        theme::window_bg()
                    },
                );
                SetTextColor(hdc, theme::text());
            }
            if on_surface {
                theme::surface_brush() as isize
            } else {
                theme::window_brush() as isize
            }
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            let control = lparam as HWND;
            let enabled = control.is_null() || unsafe { IsWindowEnabled(control) != 0 };
            unsafe {
                SetBkColor(hdc, theme::input_bg());
                SetTextColor(
                    hdc,
                    if enabled {
                        theme::text()
                    } else {
                        theme::text_disabled()
                    },
                );
            }
            theme::input_brush() as isize
        }
        WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            unsafe {
                SetBkColor(hdc, theme::surface());
                SetTextColor(hdc, theme::text());
            }
            theme::surface_brush() as isize
        }
        WM_CLOSE => {
            apply_text_edits(app);
            app.cancel_capture();
            persist_ui_state(app);
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u32 == WA_INACTIVE && app.capture_active {
                app.cancel_capture();
                app.set_status("Назначение отменено: окно потеряло фокус.", false);
            }
            for id in [
                EDIT_PAUSE,
                EDIT_UNDO,
                EDIT_EXCEPTION_WORDS,
                EDIT_DATA_WORD,
                EDIT_DATA_SEARCH,
                EDIT_HISTORY_LIMIT,
                EDIT_SNIPPET_TRIGGER,
                EDIT_SNIPPET_TEXT,
            ] {
                let control = GetDlgItem(hwnd, id);
                if !control.is_null() {
                    unsafe {
                        win32::invalidate(control);
                    }
                }
            }
            0
        }
        WM_DPICHANGED => {
            let dpi = ((wparam >> 16) & 0xFFFF) as u32;
            app.ensure_fonts(dpi);
            let suggested = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            apply_fonts(hwnd, app);
            layout_controls(hwnd, app);
            unsafe {
                win32::invalidate(hwnd);
            }
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

pub fn is_message_for_settings(hwnd: HWND, message: &mut MSG) -> bool {
    if hwnd.is_null() {
        return false;
    }
    unsafe { IsDialogMessageW(hwnd, message as *const MSG) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_DPIS: [u32; 3] = [96, 120, 144];

    fn client_width(dpi: u32) -> i32 {
        win32::scale(CLIENT_WIDTH, dpi)
    }

    fn client_height(dpi: u32) -> i32 {
        win32::scale(CLIENT_HEIGHT, dpi)
    }

    fn assert_fits(label: &str, placements: &[Placement], max_x: i32, max_y: i32) {
        for control in placements {
            assert!(
                control.left >= 0 && control.top >= 0,
                "{label}: {:?} starts outside the client area",
                control
            );
            assert!(
                control.right() <= max_x,
                "{label}: {:?} exceeds client width {max_x}",
                control
            );
            assert!(
                control.bottom() <= max_y,
                "{label}: {:?} exceeds client height {max_y}",
                control
            );
            assert!(
                control.width > 0 && control.height > 0,
                "{label}: {:?} has no area",
                control
            );
        }
    }

    fn assert_inside(label: &str, placements: &[Placement], dpi: u32) {
        assert_fits(label, placements, client_width(dpi), client_height(dpi));
    }

    fn assert_no_overlap(label: &str, placements: &[Placement]) {
        for (index, first) in placements.iter().enumerate() {
            for second in placements.iter().skip(index + 1) {
                assert!(
                    !first.overlaps(second),
                    "{label}: {:?} overlaps {:?}",
                    first,
                    second
                );
            }
        }
    }

    fn find_placement<'a>(label: &str, placements: &'a [Placement], id: i32) -> &'a Placement {
        placements
            .iter()
            .find(|control| control.id == id)
            .unwrap_or_else(|| panic!("{label}: missing control {id}"))
    }

    #[test]
    fn saved_client_size_defaults_and_clamps_out_of_range_values() {
        assert_eq!(saved_logical_client_size(None, None), (760, 620));
        assert_eq!(saved_logical_client_size(Some(940), Some(720)), (940, 720));
        assert_eq!(
            saved_logical_client_size(Some(100), Some(100)),
            (MIN_CLIENT_WIDTH, MIN_CLIENT_HEIGHT)
        );
        assert_eq!(
            saved_logical_client_size(Some(50_000), Some(-5)),
            (MAX_CLIENT_WIDTH, MIN_CLIENT_HEIGHT)
        );
    }

    #[test]
    fn logical_client_size_roundtrips_at_supported_dpis() {
        for dpi in [96, 120, 144, 192] {
            for logical in [MIN_CLIENT_WIDTH, 940, 1234] {
                let pixels = win32::scale(logical, dpi);
                assert_eq!(px_to_logical(pixels, dpi), logical);
            }
        }
    }

    #[test]
    fn settings_window_is_resizable_with_minimum_client_size() {
        for dpi in TEST_DPIS {
            assert_ne!(settings_style() & WS_THICKFRAME, 0);
            assert_ne!(settings_style() & WS_MAXIMIZEBOX, 0);
            let expected = unsafe {
                win32::adjust_window_size(
                    settings_style(),
                    settings_ex_style(),
                    dpi,
                    win32::scale(MIN_CLIENT_WIDTH, dpi),
                    win32::scale(MIN_CLIENT_HEIGHT, dpi),
                )
            };
            assert_eq!(minimum_window_size(dpi), expected);
            assert!(expected.0 > win32::scale(MIN_CLIENT_WIDTH, dpi));
            assert!(expected.1 > win32::scale(MIN_CLIENT_HEIGHT, dpi));
        }
    }

    #[test]
    fn default_metrics_match_original_fixed_layout() {
        for dpi in TEST_DPIS {
            let s = |value: i32| win32::scale(value, dpi);
            let m = metrics(dpi, client_height(dpi));
            assert_eq!(m.list_top, s(132));
            assert_eq!(m.list_height, s(194));
            assert_eq!(m.button_top, s(336));
            assert_eq!(m.checkbox_top, s(398));
            assert_eq!(m.status_top, s(512));
            assert_eq!(m.footer_top, s(550));
            assert_eq!(m.hint_top, s(574));
            assert_eq!(m.process_list_top, s(152));
            assert_eq!(m.process_list_height, s(356));
            assert_eq!(m.exceptions_count_top, s(514));
            assert_eq!(m.exceptions_status_top, s(540));
        }
    }

    #[test]
    fn taller_window_expands_lists_and_keeps_bottom_anchored() {
        for dpi in TEST_DPIS {
            let s = |value: i32| win32::scale(value, dpi);
            let margin = s(24);
            let extra_height = s(160);
            let extra_width = s(180);
            let base_height = client_height(dpi);
            let tall_height = base_height + extra_height;
            let base = metrics(dpi, base_height);
            let tall = metrics(dpi, tall_height);
            assert_eq!(tall.status_top - base.status_top, extra_height);
            assert_eq!(tall.footer_top - base.footer_top, extra_height);
            assert_eq!(tall.hint_top - base.hint_top, extra_height);
            assert_eq!(
                tall.exceptions_status_top - base.exceptions_status_top,
                extra_height
            );
            assert_eq!(
                tall.exceptions_count_top - base.exceptions_count_top,
                extra_height
            );
            assert_eq!(
                tall.button_top - base.button_top,
                extra_height,
                "layouts actions move down with the status line"
            );
            assert_eq!(
                tall.checkbox_top - base.checkbox_top,
                extra_height,
                "layouts checkboxes move down with the status line"
            );
            assert_eq!(tall.list_height - base.list_height, extra_height);
            assert_eq!(
                tall.process_list_height - base.process_list_height,
                extra_height
            );

            let width = client_width(dpi) + extra_width;
            let grid = content_grid(width, margin, dpi);
            for mode in [DATA_HISTORY, DATA_RULES, DATA_WORDS, DATA_SNIPPETS] {
                let base_placements = data_page_placements(
                    &content_grid(client_width(dpi), margin, dpi),
                    dpi,
                    mode,
                    base.status_top,
                );
                let tall_placements = data_page_placements(&grid, dpi, mode, tall.status_top);
                let base_list = find_placement("base data", &base_placements, LIST_DATA);
                let tall_list = find_placement("tall data", &tall_placements, LIST_DATA);
                assert_eq!(tall_list.left, base_list.left);
                assert_eq!(tall_list.top, base_list.top);
                assert_eq!(tall_list.width, base_list.width + extra_width);
                assert_eq!(tall_list.height, base_list.height + extra_height);
                assert_fits("tall data", &tall_placements, width, tall_height);
                let visible: Vec<Placement> = tall_placements
                    .iter()
                    .copied()
                    .filter(|control| match control.id {
                        BTN_DATA_ACTION | EDIT_DATA_SEARCH | EDIT_HISTORY_LIMIT
                        | BTN_HISTORY_LIMIT => mode == DATA_HISTORY,
                        EDIT_DATA_WORD | BTN_DATA_ADD => mode == DATA_WORDS,
                        EDIT_SNIPPET_TRIGGER | EDIT_SNIPPET_TEXT | BTN_SNIPPET_ADD
                        | BTN_SNIPPET_NEW | CHK_SNIPPET_ENABLED => mode == DATA_SNIPPETS,
                        _ => true,
                    })
                    .collect();
                assert_no_overlap("tall data", &visible);
                for control in &visible {
                    if matches!(
                        control.id,
                        BTN_DATA_ACTION | BTN_DATA_DELETE | EDIT_DATA_WORD | BTN_DATA_ADD
                    ) {
                        assert!(
                            control.top >= tall_list.bottom() + s(8),
                            "action row must stay below the expanded list"
                        );
                        assert!(
                            (tall.status_top - control.bottom() - s(26)).abs() <= 1,
                            "action row stays anchored above the status line"
                        );
                    }
                }
            }

            let guide_grid = content_grid(width, margin, dpi);
            let cards = guide_card_rects(&guide_grid, dpi);
            for card in cards {
                assert!(card.left >= margin && card.right <= width - margin);
                assert!(card.bottom + s(12) <= tall.status_top);
            }
        }
    }

    #[test]
    fn tab_bar_fits_six_equal_tabs_with_gaps_at_supported_dpis() {
        for dpi in TEST_DPIS {
            let margin = win32::scale(24, dpi);
            let tabs = tab_placements(client_width(dpi), margin, dpi);
            assert_eq!(tabs.len(), TAB_COUNT);
            assert_eq!(
                tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
                vec![
                    TAB_LAYOUTS,
                    TAB_AUTOCORRECT,
                    TAB_EXCEPTIONS,
                    TAB_DATA,
                    TAB_MORE,
                    TAB_GUIDE
                ]
            );
            for pair in tabs.windows(2) {
                assert_eq!(pair[0].width, pair[1].width, "tabs must be equal width");
                assert_eq!(
                    pair[1].left - pair[0].right(),
                    win32::scale(TAB_GAP, dpi),
                    "tabs must keep a fixed gap"
                );
            }
            assert_eq!(tabs[0].left, margin);
            assert_eq!(tabs[5].right(), client_width(dpi) - margin);
            assert_inside("tab bar", &tabs, dpi);
            assert_no_overlap("tab bar", &tabs);
            for tab in tabs {
                assert_eq!(tab.top, win32::scale(TAB_TOP, dpi));
                assert_eq!(tab.height, win32::scale(TAB_HEIGHT, dpi));
                assert!(tab.bottom() <= win32::scale(TAB_SEPARATOR_TOP, dpi));
                assert!(tab.width >= win32::scale(90, dpi));
            }
            assert!(
                win32::scale(TAB_SEPARATOR_TOP, dpi) + win32::scale(12, dpi)
                    <= win32::scale(78, dpi),
                "separator must stay above page headings"
            );
        }
    }

    #[test]
    fn tab_bar_uses_extra_width_without_overlap() {
        for dpi in TEST_DPIS {
            let margin = win32::scale(24, dpi);
            let wider = client_width(dpi) + win32::scale(120, dpi);
            let tabs = tab_placements(wider, margin, dpi);
            for pair in tabs.windows(2) {
                assert_eq!(pair[0].width, pair[1].width);
                assert_eq!(pair[1].left - pair[0].right(), win32::scale(8, dpi));
            }
            assert_eq!(tabs[TAB_COUNT - 1].right(), wider - margin);
        }
    }

    #[test]
    fn page_keys_roundtrip_all_pages() {
        for page in [
            PAGE_LAYOUTS,
            PAGE_AUTOCORRECT,
            PAGE_EXCEPTIONS,
            PAGE_MORE,
            PAGE_DATA,
            PAGE_GUIDE,
        ] {
            assert_eq!(page_from_key(page_key(page)), page);
        }
        assert_eq!(page_key(PAGE_GUIDE), "guide");
    }

    #[test]
    fn guide_tab_controls_are_registered() {
        assert!(is_tab(TAB_GUIDE));
        let entries = page_entries();
        assert!(entries.contains(&(TAB_GUIDE, u8::MAX)));
        for id in [BTN_OPEN_GUIDE, BTN_OPEN_GUIDE_FOLDER] {
            assert!(
                entries.contains(&(id, PAGE_GUIDE)),
                "control {id} must be shown on the guide page"
            );
        }
    }

    #[test]
    fn guide_page_buttons_and_cards_fit_without_overlap() {
        for dpi in TEST_DPIS {
            let margin = win32::scale(24, dpi);
            let grid = content_grid(client_width(dpi), margin, dpi);
            let placements = guide_page_placements(&grid, dpi);
            assert_eq!(placements.len(), 2);
            assert_inside("guide page", &placements, dpi);
            assert_no_overlap("guide page", &placements);
            let open = find_placement("guide page", &placements, BTN_OPEN_GUIDE);
            let folder = find_placement("guide page", &placements, BTN_OPEN_GUIDE_FOLDER);
            assert_eq!(open.left, grid.x1);
            assert_eq!(folder.left, grid.second_x);
            assert_eq!(open.width, grid.half_width);
            assert_eq!(folder.width, grid.half_width);
            assert_eq!(folder.left - open.right(), grid.gap);

            let cards = guide_card_rects(&grid, dpi);
            let card_gap = win32::scale(GUIDE_CARD_GAP, dpi);
            assert_eq!(cards[0].left, grid.x1);
            assert_eq!(cards[1].left, grid.second_x);
            assert_eq!(cards[0].right, open.left + open.width);
            assert!((cards[1].right - grid.right).abs() <= 1);
            assert_eq!(cards[0].top, win32::scale(GUIDE_CARD_TOP, dpi));
            assert!(
                open.top + open.height + win32::scale(8, dpi) <= cards[0].top,
                "buttons must stay above the cards"
            );
            for (index, card) in cards.iter().enumerate() {
                assert!(card.left >= margin && card.right <= grid.right);
                assert_eq!(card.bottom - card.top, win32::scale(GUIDE_CARD_HEIGHT, dpi));
                assert!(card.bottom <= win32::scale(500, dpi));
                if index >= 2 {
                    let above = &cards[index - 2];
                    assert_eq!(card.left, above.left);
                    assert_eq!(card.right, above.right);
                    assert_eq!(card.top, above.bottom + card_gap);
                }
            }
            assert!(
                cards
                    .iter()
                    .all(|card| card.bottom + win32::scale(12, dpi) <= win32::scale(512, dpi)),
                "cards must leave room for the status line"
            );
            let lines_needed = |text: &str, width: i32| -> usize {
                let mut line = String::new();
                let mut lines = 1;
                for word in text.split_whitespace() {
                    let candidate = if line.is_empty() {
                        word.to_string()
                    } else {
                        format!("{line} {word}")
                    };
                    // Conservative estimate for Segoe UI 9.5pt: average glyph
                    // advance is below 0.56 * em (13 px at 100% DPI).
                    let max_chars = (width as f32 / (13.0 * 0.55)).floor() as usize;
                    if !line.is_empty() && candidate.chars().count() > max_chars {
                        lines += 1;
                        line = word.to_string();
                    } else {
                        line = candidate;
                    }
                }
                lines
            };
            let min_text_width = grid.half_width - win32::scale(36, dpi);
            let max_lines = GUIDE_BULLET_STEP / 17;
            for (title, bullets) in GUIDE_CARDS {
                assert!(!title.trim().is_empty());
                for bullet in bullets {
                    assert!(
                        lines_needed(bullet, min_text_width) <= max_lines as usize,
                        "guide bullet must fit its card: {bullet}"
                    );
                }
            }
        }
    }

    #[test]
    fn interface_page_buttons_do_not_overlap_and_leave_room_for_labels() {
        for dpi in TEST_DPIS {
            let margin = win32::scale(24, dpi);
            let grid = content_grid(client_width(dpi), margin, dpi);
            let placements = more_page_placements(&grid, dpi);
            assert_eq!(placements.len(), 13);
            assert_inside("interface page", &placements, dpi);
            assert_no_overlap("interface page", &placements);
            let lowest_button = placements
                .iter()
                .map(|control| control.bottom())
                .max()
                .unwrap_or(0);
            assert!(
                lowest_button <= win32::scale(366, dpi),
                "buttons must stay above the explanatory labels"
            );
            assert!(lowest_button < win32::scale(378, dpi));
            let updates = placements
                .iter()
                .find(|control| control.id == BTN_CHECK_UPDATES)
                .expect("updates placement");
            let diagnostics = placements
                .iter()
                .find(|control| control.id == BTN_COPY_DIAG)
                .expect("diagnostics placement");
            let backups = placements
                .iter()
                .find(|control| control.id == BTN_BACKUPS)
                .expect("backups placement");
            assert_eq!(updates.top, backups.top);
            assert_eq!(backups.top, diagnostics.top);
            assert_eq!(updates.width, grid.col_width);
            assert_eq!(diagnostics.width, grid.col_width);
            assert_eq!(backups.width, grid.col_width);
            assert_eq!(diagnostics.left - updates.right(), grid.gap);
            assert_eq!(backups.left - diagnostics.right(), grid.gap);
            assert_eq!(backups.right(), grid.x3 + grid.col_width);
        }
    }

    #[test]
    fn data_page_controls_do_not_overlap_in_every_mode() {
        for dpi in TEST_DPIS {
            let margin = win32::scale(24, dpi);
            let s = |value: i32| win32::scale(value, dpi);
            let grid = content_grid(client_width(dpi), margin, dpi);
            let status_top = metrics(dpi, client_height(dpi)).status_top;
            for mode in [DATA_HISTORY, DATA_RULES, DATA_WORDS, DATA_SNIPPETS] {
                let placements = data_page_placements(&grid, dpi, mode, status_top);
                let label = format!("data page mode {mode} at {dpi} DPI");
                assert_eq!(placements.len(), 17);
                assert_inside(&label, &placements, dpi);
                let visible: Vec<Placement> = placements
                    .iter()
                    .copied()
                    .filter(|control| match control.id {
                        BTN_DATA_ACTION | EDIT_DATA_SEARCH | EDIT_HISTORY_LIMIT
                        | BTN_HISTORY_LIMIT => mode == DATA_HISTORY,
                        EDIT_DATA_WORD | BTN_DATA_ADD => mode == DATA_WORDS,
                        EDIT_SNIPPET_TRIGGER | EDIT_SNIPPET_TEXT | BTN_SNIPPET_ADD
                        | BTN_SNIPPET_NEW | CHK_SNIPPET_ENABLED => mode == DATA_SNIPPETS,
                        _ => true,
                    })
                    .collect();
                assert_no_overlap(&label, &visible);

                let list = find_placement(&label, &placements, LIST_DATA);
                assert_eq!(list.left, margin + 1);
                assert_eq!(list.width, grid.width - 2);
                assert_eq!(list.top, s(if mode == DATA_SNIPPETS { 308 } else { 208 }));
                assert_eq!(list.bottom(), s(446));
                for control in &visible {
                    if matches!(
                        control.id,
                        BTN_DATA_ACTION | BTN_DATA_DELETE | EDIT_DATA_WORD | BTN_DATA_ADD
                    ) {
                        assert!(
                            control.top >= list.bottom() + s(8),
                            "action row must be separated from the list"
                        );
                    }
                }
                if mode == DATA_HISTORY {
                    let search = find_placement(&label, &placements, EDIT_DATA_SEARCH);
                    let limit = find_placement(&label, &placements, EDIT_HISTORY_LIMIT);
                    let apply = find_placement(&label, &placements, BTN_HISTORY_LIMIT);
                    assert!(search.width > 0);
                    assert!(search.left >= margin + s(46) + s(8));
                    assert!(limit.right() + s(8) <= apply.left);
                    assert!(search.bottom() + s(6) <= list.top);
                }
                if mode == DATA_SNIPPETS {
                    let trigger = find_placement(&label, &placements, EDIT_SNIPPET_TRIGGER);
                    let checkbox = find_placement(&label, &placements, CHK_SNIPPET_ENABLED);
                    let new = find_placement(&label, &placements, BTN_SNIPPET_NEW);
                    let add = find_placement(&label, &placements, BTN_SNIPPET_ADD);
                    let text = find_placement(&label, &placements, EDIT_SNIPPET_TEXT);
                    assert_eq!(trigger.top, s(172));
                    assert_eq!(trigger.height, s(28));
                    assert_eq!(checkbox.top, trigger.top);
                    assert_eq!(checkbox.height, s(28));
                    assert_eq!(new.top, trigger.top);
                    assert_eq!(add.top, trigger.top);
                    assert_eq!(add.right(), grid.right);
                    assert!(trigger.right() + s(8) <= checkbox.left);
                    assert!(checkbox.right() + s(8) <= new.left);
                    assert!(new.right() + s(8) <= add.left);
                    assert_eq!(text.left, trigger.left);
                    assert_eq!(text.right(), grid.right);
                    assert_eq!(text.top, s(206));
                    assert_eq!(text.height, s(68));
                    assert!(text.bottom() + s(6) <= s(280));
                    assert!(s(302) + s(6) <= list.top);
                    assert!(add.bottom() + s(6) <= list.top);
                }
            }

            let words = data_page_placements(&grid, dpi, DATA_WORDS, status_top);
            let words_edit = find_placement("words", &words, EDIT_DATA_WORD);
            let words_add = find_placement("words", &words, BTN_DATA_ADD);
            let history_delete = find_placement("words", &words, BTN_DATA_DELETE);
            assert!(words_edit.width > 0);
            assert_eq!(
                history_delete.left - words_add.right(),
                win32::scale(10, dpi),
                "edit/add/delete row keeps the standard gap"
            );
        }
    }

    #[test]
    fn snippet_editor_controls_are_registered() {
        assert!(is_checkbox(CHK_SNIPPET_ENABLED));
        let entries = page_entries();
        for id in [
            EDIT_SNIPPET_TRIGGER,
            EDIT_SNIPPET_TEXT,
            BTN_SNIPPET_ADD,
            BTN_SNIPPET_NEW,
            CHK_SNIPPET_ENABLED,
        ] {
            assert!(
                entries
                    .iter()
                    .any(|&(entry_id, page)| entry_id == id && page == PAGE_DATA),
                "control {id} must be shown on the data page"
            );
        }
    }

    #[test]
    fn snippet_editor_text_uses_crlf_line_breaks() {
        assert_eq!(snippet_edit_text("a\nb\r\nc\rd"), "a\r\nb\r\nc\r\nd");
        assert_eq!(snippet_edit_text("single line"), "single line");
        assert_eq!(snippet_edit_text(""), "");
    }

    #[test]
    fn data_mode_keys_roundtrip_all_modes() {
        for mode in [DATA_HISTORY, DATA_RULES, DATA_WORDS, DATA_SNIPPETS] {
            assert_eq!(data_mode_from_key(data_mode_key(mode)), mode);
        }
    }

    #[test]
    fn process_toggle_hit_covers_switch_but_not_row_gutter() {
        for dpi in TEST_DPIS {
            let row = RECT {
                left: 0,
                top: 0,
                right: win32::scale(712, dpi),
                bottom: win32::scale(54, dpi),
            };
            let card = process_row_card(&row, dpi);
            let toggle = process_toggle_rect(&card, dpi);
            assert!(!process_toggle_hit(&row, dpi, toggle.left - 1));
            assert!(process_toggle_hit(&row, dpi, toggle.left));
            assert!(process_toggle_hit(&row, dpi, toggle.right - 1));
            assert!(!process_toggle_hit(&row, dpi, toggle.right));
            assert!(!process_toggle_hit(
                &row,
                dpi,
                row.right - win32::scale(8, dpi)
            ));
            assert!(!process_toggle_hit(
                &row,
                dpi,
                row.left + win32::scale(30, dpi)
            ));
        }
    }

    #[test]
    fn snippet_dirty_detection_ignores_equivalent_saved_text() {
        let stored = snippets::Snippet {
            trigger: "trg".to_string(),
            replacement: "line1\nline2".to_string(),
            enabled: true,
        };
        let disabled = snippets::Snippet {
            enabled: false,
            ..stored.clone()
        };
        assert!(!snippet_fields_differ(
            "  trg  ",
            "line1\r\nline2",
            true,
            Some(&stored)
        ));
        assert!(!snippet_fields_differ(
            "trg",
            "line1\r\nline2",
            false,
            Some(&disabled)
        ));
        assert!(snippet_fields_differ(
            "trg",
            "line1\r\nline2",
            true,
            Some(&disabled)
        ));
        assert!(snippet_fields_differ(
            "other",
            "line1\r\nline2",
            true,
            Some(&stored)
        ));
        assert!(snippet_fields_differ(
            "trg",
            "line1\r\nchanged",
            true,
            Some(&stored)
        ));
        assert!(snippet_fields_differ("", "text", true, Some(&stored)));
        assert!(snippet_fields_differ(
            "bad trigger",
            "text",
            true,
            Some(&stored)
        ));
    }

    #[test]
    fn snippet_dirty_detection_treats_new_form_as_clean_until_edited() {
        assert!(!snippet_fields_differ("", "", true, None));
        assert!(!snippet_fields_differ("   ", "", true, None));
        assert!(snippet_fields_differ("abc", "", true, None));
        assert!(snippet_fields_differ("", "text", true, None));
        assert!(snippet_fields_differ("", "", false, None));
    }
}
