use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DrawFocusRect, EndPaint, SetBkColor, SetTextColor, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HDC, PAINTSTRUCT,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    SetWindowTheme, DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON, ODT_LISTBOX,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, VK_RETURN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DrawIconEx, GetClientRect, GetDlgItem,
    GetParent, GetWindowLongPtrW, GetWindowTextW, IsDialogMessageW, MoveWindow, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, BS_OWNERDRAW, CREATESTRUCTW, DI_NORMAL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GWLP_USERDATA, GWLP_WNDPROC, HMENU, LBN_DBLCLK,
    LBN_SELCHANGE, LBS_HASSTRINGS, LBS_NOTIFY, LBS_OWNERDRAWFIXED, LB_ADDSTRING, LB_GETCURSEL,
    LB_GETITEMRECT, LB_ITEMFROMPOINT, LB_RESETCONTENT, LB_SETCURSEL, LB_SETITEMDATA,
    LB_SETITEMHEIGHT, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, WA_INACTIVE, WM_ACTIVATE,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_NCCREATE, WM_PAINT, WM_SETFONT, WNDPROC, WS_CAPTION, WS_CHILD,
    WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_CONTROLPARENT, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::app::{ActionKey, App};
use crate::autostart;
use crate::config::{ModifierAction, ThemeMode, TrayIndicator};
use crate::history;
use crate::hotkeys;
use crate::processes;
use crate::theme;
use crate::win32;

const CLASS_NAME: &str = "MyKeySwitch.SettingsWindow";
const CLIENT_WIDTH: i32 = 760;
const CLIENT_HEIGHT: i32 = 620;

const PAGE_LAYOUTS: u8 = 0;
const PAGE_AUTOCORRECT: u8 = 1;
const PAGE_EXCEPTIONS: u8 = 2;
const PAGE_MORE: u8 = 3;

const LIST_ID: i32 = 200;
const LIST_PROCESSES: i32 = 201;
const BTN_ASSIGN: i32 = 100;
const BTN_RESET: i32 = 101;
const BTN_REFRESH: i32 = 102;
const CHK_AUTOSTART: i32 = 103;
const CHK_AUTOCORRECT: i32 = 104;

const TAB_LAYOUTS: i32 = 110;
const TAB_AUTOCORRECT: i32 = 111;
const TAB_MORE: i32 = 112;
const TAB_EXCEPTIONS: i32 = 113;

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
const EDIT_REPO: i32 = 154;
const BTN_OPEN_DATA: i32 = 155;
const BTN_OPEN_CONFIG: i32 = 156;
const BTN_CHECK_UPDATES: i32 = 157;
const BTN_ADD_PROCESS: i32 = 158;
const BTN_REFRESH_PROCESSES: i32 = 159;

const BN_CLICKED: u32 = 0;
const EN_KILLFOCUS: u32 = 0x0200;

struct LayoutMetrics {
    margin: i32,
    list_top: i32,
    list_height: i32,
    button_top: i32,
    button_height: i32,
    assign_width: i32,
    reset_width: i32,
    refresh_width: i32,
    gap: i32,
    checkbox_top: i32,
    checkbox_height: i32,
    checkbox_width: i32,
    status_top: i32,
    footer_top: i32,
    hint_top: i32,
}

fn metrics(dpi: u32) -> LayoutMetrics {
    LayoutMetrics {
        margin: win32::scale(24, dpi),
        list_top: win32::scale(132, dpi),
        list_height: win32::scale(194, dpi),
        button_top: win32::scale(336, dpi),
        button_height: win32::scale(30, dpi),
        assign_width: win32::scale(210, dpi),
        reset_width: win32::scale(110, dpi),
        refresh_width: win32::scale(150, dpi),
        gap: win32::scale(10, dpi),
        checkbox_top: win32::scale(398, dpi),
        checkbox_height: win32::scale(24, dpi),
        checkbox_width: win32::scale(200, dpi),
        status_top: win32::scale(512, dpi),
        footer_top: win32::scale(550, dpi),
        hint_top: win32::scale(574, dpi),
    }
}

pub fn create(app: &mut App) -> anyhow::Result<HWND> {
    unsafe {
        win32::register_class(CLASS_NAME, Some(settings_wndproc), theme::window_brush())?;
    }

    let dpi = win32::system_dpi();
    app.ensure_fonts(dpi);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let ex_style = WS_EX_APPWINDOW | WS_EX_CONTROLPARENT;
    let (width, height) = unsafe {
        win32::adjust_window_size(
            style,
            ex_style,
            dpi,
            win32::scale(CLIENT_WIDTH, dpi),
            win32::scale(CLIENT_HEIGHT, dpi),
        )
    };
    let area = unsafe { win32::work_area() };
    let x = area.left + ((area.right - area.left) - width) / 2;
    let y = area.top + ((area.bottom - area.top) - height) / 2;

    let class_name = win32::to_wide(CLASS_NAME);
    let title = win32::to_wide("MyKeySwitch");
    let app_ptr = app as *mut App as *const c_void;
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x.max(area.left),
            y.max(area.top),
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
        let old = SetWindowLongPtrW(
            process_list,
            GWLP_WNDPROC,
            process_list_proc as *const () as usize as isize,
        );
        PROCESS_LIST_OLD_PROC.store(old, Ordering::Relaxed);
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
        (TAB_MORE, "Интерфейс и обновления"),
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
    create_edit(hwnd, hinstance, EDIT_REPO, single_line_edit())?;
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

    apply_fonts(hwnd, app);
    layout_controls(hwnd, app);
    switch_page(app, PAGE_LAYOUTS);
    Ok(())
}

fn single_line_edit() -> u32 {
    WS_CHILD | WS_VISIBLE | WS_TABSTOP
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

/// Reapply the current theme to native children that draw their own
/// scrollbars (lists and multiline edits).
pub fn apply_control_themes(app: &App) {
    if app.settings.is_null() {
        return;
    }
    for id in [
        LIST_ID,
        LIST_PROCESSES,
        EDIT_PAUSE,
        EDIT_UNDO,
        EDIT_EXCEPTION_WORDS,
        EDIT_REPO,
    ] {
        let control = unsafe { GetDlgItem(app.settings, id) };
        if !control.is_null() {
            apply_control_theme(control);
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
            WS_EX_CLIENTEDGE,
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
    Ok(())
}

fn apply_fonts(hwnd: HWND, app: &App) {
    let ids = [
        LIST_ID,
        LIST_PROCESSES,
        BTN_ASSIGN,
        BTN_RESET,
        BTN_REFRESH,
        CHK_AUTOSTART,
        CHK_AUTOCORRECT,
        TAB_LAYOUTS,
        TAB_AUTOCORRECT,
        TAB_EXCEPTIONS,
        TAB_MORE,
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
        EDIT_REPO,
        BTN_OPEN_DATA,
        BTN_OPEN_CONFIG,
        BTN_ADD_PROCESS,
        BTN_REFRESH_PROCESSES,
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
    if client.right < 100 {
        client.right = win32::scale(CLIENT_WIDTH, app.dpi);
    }
    let dpi = app.dpi;
    let m = metrics(dpi);
    let s = |value: i32| win32::scale(value, dpi);
    let width = (client.right - m.margin * 2).max(s(200));
    let right = m.margin + width;
    let place = |id: i32, x: i32, y: i32, w: i32, h: i32| unsafe {
        let control = GetDlgItem(hwnd, id);
        if !control.is_null() {
            MoveWindow(control, x, y, w, h, 1);
        }
    };

    unsafe {
        let list = GetDlgItem(hwnd, LIST_ID);
        if !list.is_null() {
            MoveWindow(
                list,
                m.margin + 1,
                m.list_top + 1,
                width - 2,
                m.list_height - 2,
                1,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                list,
                LB_SETITEMHEIGHT,
                0,
                s(34) as isize,
            );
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

    // Tab bar.
    let tab_y = s(16);
    place(TAB_LAYOUTS, m.margin, tab_y, s(130), s(32));
    place(TAB_AUTOCORRECT, m.margin + s(138), tab_y, s(170), s(32));
    place(TAB_EXCEPTIONS, m.margin + s(316), tab_y, s(140), s(32));
    place(TAB_MORE, m.margin + s(464), tab_y, s(240), s(32));

    // Autocorrection page.
    let x1 = m.margin;
    let x2 = m.margin + s(210);
    let x3 = m.margin + s(430);
    place(CHK_EARLY, x1, s(132), s(200), s(24));
    place(CHK_TYPOS, x2, s(132), s(200), s(24));
    place(CHK_DOUBLE_CAPS, x3, s(132), s(230), s(24));
    place(CHK_TELEGRAM, x1, s(162), s(200), s(24));
    place(CHK_CONTEXT, x3, s(192), s(250), s(24));
    place(CHK_DOUBLE_SHIFT, x2, s(162), s(200), s(24));
    place(CHK_BOTH_SHIFT, x3, s(162), s(230), s(24));
    place(CHK_NOTIFY, x1, s(192), s(200), s(24));
    place(CHK_SOUND, x2, s(192), s(200), s(24));
    place(CHK_HISTORY, x1, s(222), s(200), s(24));
    place(BTN_CLEAR_HISTORY, x2, s(218), s(180), s(30));
    place(BTN_CLEAR_RULES, x3, s(218), s(180), s(30));
    place(EDIT_PAUSE, s(140), s(260), s(70), s(26));
    place(EDIT_UNDO, s(370), s(260), s(90), s(26));
    place(BTN_SINGLE_SHIFT, x1, s(302), s(240), s(30));
    place(BTN_SINGLE_CTRL, x2, s(302), s(240), s(30));
    place(BTN_MANUAL_KEY, x1, s(356), s(215), s(30));
    place(BTN_UNDO_KEY, x2, s(356), s(215), s(30));
    place(BTN_SUSPEND_KEY, x3, s(356), s(230), s(30));
    place(BTN_SEL_LAYOUT_KEY, x1, s(392), s(215), s(30));
    place(BTN_SEL_CASE_KEY, x2, s(392), s(215), s(30));
    place(BTN_SEL_TRANSLIT_KEY, x3, s(392), s(230), s(30));
    place(EDIT_EXCEPTION_WORDS, x1, s(446), width, s(52));

    // Exceptions page.
    unsafe {
        let process_list = GetDlgItem(hwnd, LIST_PROCESSES);
        if !process_list.is_null() {
            MoveWindow(process_list, m.margin, s(152), width, s(356), 1);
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

    // Interface and updates page.
    place(BTN_THEME, x1, s(132), s(280), s(32));
    place(BTN_TRAY, m.margin + s(296), s(132), s(280), s(32));
    place(CHK_UPDATES, x1, s(194), s(220), s(24));
    place(CHK_INSTALL_ON_EXIT, x2, s(194), s(250), s(24));
    place(EDIT_REPO, x1, s(246), s(360), s(26));
    place(BTN_CHECK_UPDATES, x1, s(286), s(240), s(32));
    place(BTN_OPEN_DATA, x1, s(330), s(240), s(32));
    place(BTN_OPEN_CONFIG, x2, s(330), s(240), s(32));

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
        (EDIT_REPO, PAGE_MORE),
        (BTN_OPEN_DATA, PAGE_MORE),
        (BTN_OPEN_CONFIG, PAGE_MORE),
    ];
    entries.extend([
        (TAB_LAYOUTS, u8::MAX),
        (TAB_AUTOCORRECT, u8::MAX),
        (TAB_EXCEPTIONS, u8::MAX),
        (TAB_MORE, u8::MAX),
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
    }
    update_buttons(app);
}

fn switch_page(app: &mut App, page: u8) {
    if app.settings.is_null() || app.settings_page == page {
        return;
    }
    apply_text_edits(app);
    app.settings_page = page;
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
        TrayIndicator::Letters => "EN / RU",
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
    let mut buffer = [0u16; 8192];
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

static PROCESS_LIST_OLD_PROC: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn process_list_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let old_proc: WNDPROC = std::mem::transmute(PROCESS_LIST_OLD_PROC.load(Ordering::Relaxed));
    match message {
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);
            theme::fill(hdc, &client, theme::window_bg());
            return 1;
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
                    let toggle = process_toggle_rect(&row, app.dpi);
                    let x = ((lparam as u32) & 0xFFFF) as u16 as i16 as i32;
                    if x >= toggle.left {
                        // A double click on the switch must not toggle it a
                        // second time after the first WM_LBUTTONUP.
                        if message == WM_LBUTTONUP {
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
    if old_proc.is_some() {
        CallWindowProcW(old_proc, hwnd, message, wparam, lparam)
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
    set_control_text(hwnd, EDIT_REPO, &app.config.updates.repo);
    unsafe {
        win32::invalidate(hwnd);
    }
}

fn split_list(text: &str) -> Vec<String> {
    text.split(['\n', '\r', ',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToString::to_string)
        .collect()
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
    let mut repo_text = app.config.updates.repo.clone();

    // Only read the fields that belong to the page currently on screen.
    // The other page's edits may not have been filled yet and would be empty.
    if page == PAGE_AUTOCORRECT {
        let pause_text = field_text(hwnd, EDIT_PAUSE);
        let undo_text = field_text(hwnd, EDIT_UNDO);
        pause = match pause_text.trim().parse::<u32>() {
            Ok(value) => value.clamp(100, 5_000),
            Err(_) => {
                app.set_status("Пауза должна быть числом от 100 до 5000 мс.", true);
                fill_autocorrect_controls(app);
                return;
            }
        };
        undo = match undo_text.trim().parse::<u32>() {
            Ok(value) => value.clamp(1_000, 120_000),
            Err(_) => {
                app.set_status("Таймаут отмены должен быть от 1000 до 120000 мс.", true);
                fill_autocorrect_controls(app);
                return;
            }
        };
        words = split_list(&field_text(hwnd, EDIT_EXCEPTION_WORDS));
    } else if page == PAGE_MORE {
        repo_text = field_text(hwnd, EDIT_REPO).trim().to_string();
        if !repo_text.is_empty() && !repo_text.contains('/') {
            app.set_status("Репозиторий укажите как owner/repo.", true);
            fill_more_controls(app);
            return;
        }
    }

    let changed = app.config.autocorrect.pause_ms != pause
        || app.config.autocorrect.undo_timeout_ms != undo
        || app.config.exceptions.words != words
        || app.config.updates.repo != repo_text;
    let repo_changed = app.config.updates.repo != repo_text;
    if !changed {
        return;
    }

    app.config.autocorrect.pause_ms = pause;
    app.config.autocorrect.undo_timeout_ms = undo;
    app.config.exceptions.words = words;
    app.config.updates.repo = repo_text;
    app.persist_settings("Настройки сохранены.");
    if repo_changed {
        app.schedule_update_check_soon();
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
        let id = if app.settings_page == PAGE_EXCEPTIONS {
            LIST_PROCESSES
        } else {
            LIST_ID
        };
        let list = GetDlgItem(app.settings, id);
        if !list.is_null() {
            SetFocus(list);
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
            GetDlgItem(hwnd, EDIT_REPO),
            GetDlgItem(hwnd, BTN_OPEN_DATA),
            GetDlgItem(hwnd, BTN_OPEN_CONFIG),
        ];
        for control in controls {
            if !control.is_null() {
                EnableWindow(control, if capture { 0 } else { 1 });
                win32::invalidate(control);
            }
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
        let m = metrics(dpi);
        let s = |value: i32| win32::scale(value, dpi);
        let text_right = client.right - m.margin;

        // Separator under the custom tab bar.
        let separator = RECT {
            left: m.margin,
            top: s(52),
            right: text_right,
            bottom: s(53),
        };
        theme::fill(hdc, &separator, theme::border_soft());

        match app.settings_page {
            PAGE_AUTOCORRECT => paint_autocorrect(app, hdc, &m, text_right),
            PAGE_EXCEPTIONS => paint_exceptions(app, hdc, &m, text_right),
            PAGE_MORE => paint_more(app, hdc, &m, text_right),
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
            s(540)
        } else {
            m.status_top
        };
        let status = RECT {
            left: m.margin,
            top: status_top,
            right: text_right,
            bottom: status_top + s(24),
        };
        win32::draw_text(
            hdc,
            &app.status,
            status,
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
        win32::draw_text(
            hdc,
            if migrated {
                "После обновления автокоррекция выключена. Включите её на вкладке «Автокоррекция»."
            } else {
                "Выберите раскладку и назначьте ей сочетание клавиш."
            },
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
        theme::frame(hdc, &panel, theme::border());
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
            top: s(514),
            right,
            bottom: s(534),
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
            "Светлая или тёмная тема, индикатор раскладки в трее и тихие обновления.",
            header,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            theme::text_muted(),
        );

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
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                app.body_font,
                theme::text_muted(),
            );
        };
        label(
            "Настройки сохраняются автоматически.",
            m.margin,
            s(164),
            right - m.margin,
        );
        label(
            "Репозиторий GitHub для обновлений (owner/repo):",
            m.margin,
            s(226),
            right - m.margin,
        );
        label(
            if app.config.updates.repo.is_empty() {
                "Пусто — проверка обновлений отключена. Установщик ставится тихо при выходе."
            } else {
                "Проверка идёт в фоне; установщик скачивается и проверяется по SHA-256."
            },
            m.margin,
            s(282),
            right - m.margin,
        );
        label(
            "История исправлений хранится локально в %LOCALAPPDATA%\\MyKeySwitch.",
            m.margin,
            s(382),
            right - m.margin,
        );
    }
}

fn draw_item(app: &mut App, dis: &DRAWITEMSTRUCT) -> bool {
    match dis.CtlType {
        ODT_LISTBOX => match dis.CtlID as i32 {
            LIST_ID => draw_list_item(app, dis),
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
        TAB_LAYOUTS | TAB_AUTOCORRECT | TAB_EXCEPTIONS | TAB_MORE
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
    )
}

fn draw_tab(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let selected = match dis.CtlID as i32 {
        TAB_LAYOUTS => app.settings_page == PAGE_LAYOUTS,
        TAB_AUTOCORRECT => app.settings_page == PAGE_AUTOCORRECT,
        TAB_EXCEPTIONS => app.settings_page == PAGE_EXCEPTIONS,
        TAB_MORE => app.settings_page == PAGE_MORE,
        _ => false,
    };
    let focused = dis.itemState & ODS_FOCUS != 0;
    let text = control_text(dis.hwndItem);
    unsafe {
        theme::fill(
            dis.hDC,
            &dis.rcItem,
            if selected {
                theme::surface()
            } else {
                theme::window_bg()
            },
        );
        if selected {
            let underline = RECT {
                left: dis.rcItem.left,
                top: dis.rcItem.bottom - 2,
                right: dis.rcItem.right,
                bottom: dis.rcItem.bottom,
            };
            theme::fill(dis.hDC, &underline, theme::accent());
        }
        win32::draw_text(
            dis.hDC,
            &text,
            dis.rcItem,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            if selected {
                app.bold_font
            } else {
                app.body_font
            },
            if selected {
                theme::accent_light()
            } else {
                theme::text_muted()
            },
        );
        if focused {
            let focus = RECT {
                left: dis.rcItem.left + 4,
                top: dis.rcItem.top + 4,
                right: dis.rcItem.right - 4,
                bottom: dis.rcItem.bottom - 6,
            };
            DrawFocusRect(dis.hDC, &focus);
        }
    }
    true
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
    let dpi = app.dpi;
    let row = dis.rcItem;
    let text_color = if selected {
        theme::accent_text()
    } else {
        theme::text()
    };
    let muted = if selected {
        theme::accent_muted()
    } else {
        theme::text_muted()
    };
    let error_color = if selected {
        theme::error_on_accent()
    } else {
        theme::error()
    };

    let icon_size = win32::scale(28, dpi);
    let dot_width = win32::scale(16, dpi);
    let flag_x = row.left + win32::scale(8, dpi) + dot_width;
    let middle = (row.top + row.bottom) / 2;
    let icon_y = middle - icon_size / 2;

    unsafe {
        theme::fill(
            dis.hDC,
            &row,
            if selected {
                theme::accent()
            } else {
                theme::surface()
            },
        );
        if !selected && index + 1 < app.layouts.len() {
            let line = RECT {
                left: row.left,
                top: row.bottom - 1,
                right: row.right,
                bottom: row.bottom,
            };
            theme::fill(dis.hDC, &line, theme::row_line());
        }
        let current = app.current_klid.as_deref() == Some(klid.as_str());
        if current {
            let dot = RECT {
                left: row.left + win32::scale(8, dpi),
                top: row.top,
                right: row.left + win32::scale(8, dpi) + dot_width,
                bottom: row.bottom,
            };
            win32::draw_text(
                dis.hDC,
                "●",
                dot,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                app.bold_font,
                if selected {
                    theme::accent_text()
                } else {
                    theme::accent_light()
                },
            );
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

        let hotkey_width = win32::scale(150, dpi);
        let hotkey_left = row.right - win32::scale(12, dpi) - hotkey_width;
        let name_left = flag_x + icon_size + win32::scale(10, dpi);
        let mut name_rect = RECT {
            left: name_left,
            top: row.top,
            right: hotkey_left - win32::scale(8, dpi),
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

        let hotkey = app.hotkey_text(&klid);
        let error = app.hotkey_errors.get(&klid).cloned();
        let text = if app.capture_active && app.capture_target.as_deref() == Some(klid.as_str()) {
            "нажмите…".to_string()
        } else if let Some(error) = &error {
            format!("⚠ {}", error_short(error))
        } else {
            hotkey.unwrap_or_else(|| "не назначено".to_string())
        };
        name_rect.left = hotkey_left;
        name_rect.right = row.right - win32::scale(12, dpi);
        name_rect.top = row.top;
        name_rect.bottom = row.bottom;
        win32::draw_text(
            dis.hDC,
            &text,
            name_rect,
            DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            if error.is_some() { error_color } else { muted },
        );

        if focused {
            let focus = RECT {
                left: row.left + 1,
                top: row.top + 1,
                right: row.right - 1,
                bottom: row.bottom - 1,
            };
            DrawFocusRect(dis.hDC, &focus);
        }
    }
    true
}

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

fn draw_process_item(app: &mut App, dis: &DRAWITEMSTRUCT) -> bool {
    if dis.CtlID != LIST_PROCESSES as u32 || dis.itemID == u32::MAX {
        return true;
    }
    let index = dis.itemData;
    let Some(entry) = app.exception_processes.get(index).cloned() else {
        return true;
    };
    let dpi = app.dpi;
    let row = dis.rcItem;
    let card = RECT {
        left: row.left + 1,
        top: row.top + win32::scale(2, dpi),
        right: row.right - 1,
        bottom: row.bottom - win32::scale(2, dpi),
    };

    unsafe {
        theme::fill(dis.hDC, &row, theme::window_bg());
        theme::round_rect(
            dis.hDC,
            &card,
            win32::scale(8, dpi),
            theme::surface(),
            theme::border_soft(),
        );
    }

    let icon_size = win32::scale(30, dpi);
    let icon_x = card.left + win32::scale(12, dpi);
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
            theme::round_rect(
                dis.hDC,
                &tile,
                win32::scale(7, dpi),
                theme::accent(),
                theme::accent(),
            );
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
    let name_left = icon_x + icon_size + win32::scale(12, dpi);
    let text_right = toggle.left - win32::scale(12, dpi);
    let name_rect = RECT {
        left: name_left,
        top: card.top + win32::scale(7, dpi),
        right: text_right,
        bottom: card.top + win32::scale(28, dpi),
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
        top: card.top + win32::scale(27, dpi),
        right: text_right,
        bottom: card.bottom - win32::scale(5, dpi),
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
    let inset = win32::scale(4, dpi);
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
            theme::surface(),
            theme::toggle_border_off(),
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

fn draw_button(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let enabled = dis.itemState & ODS_DISABLED == 0;
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let dpi = app.dpi;
    let fill = if pressed {
        theme::button_pressed()
    } else {
        theme::button_bg()
    };
    let border = if !enabled {
        theme::border_soft()
    } else if pressed {
        theme::accent()
    } else if focused {
        theme::accent_light()
    } else {
        theme::button_border()
    };
    let text_color = if enabled {
        theme::text()
    } else {
        theme::text_disabled()
    };
    let text = control_text(dis.hwndItem);

    unsafe {
        theme::round_rect(dis.hDC, &dis.rcItem, win32::scale(6, dpi), fill, border);
        let mut text_rect = dis.rcItem;
        text_rect.left += win32::scale(8, dpi);
        text_rect.right -= win32::scale(8, dpi);
        win32::draw_text(
            dis.hDC,
            &text,
            text_rect,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            app.body_font,
            text_color,
        );
        if focused {
            let focus = RECT {
                left: dis.rcItem.left + win32::scale(4, dpi),
                top: dis.rcItem.top + win32::scale(4, dpi),
                right: dis.rcItem.right - win32::scale(4, dpi),
                bottom: dis.rcItem.bottom - win32::scale(4, dpi),
            };
            DrawFocusRect(dis.hDC, &focus);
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
        _ => false,
    }
}

fn draw_checkbox(app: &App, dis: &DRAWITEMSTRUCT) -> bool {
    let enabled = dis.itemState & ODS_DISABLED == 0;
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let focused = dis.itemState & ODS_FOCUS != 0;
    let checked = checkbox_checked(app, dis.CtlID as i32);
    let dpi = app.dpi;
    let box_size = win32::scale(16, dpi);
    let radius = win32::scale(4, dpi);
    let left = dis.rcItem.left;
    let top = (dis.rcItem.top + dis.rcItem.bottom - box_size) / 2;
    let box_rect = RECT {
        left,
        top,
        right: left + box_size,
        bottom: top + box_size,
    };
    let text = control_text(dis.hwndItem);

    unsafe {
        theme::fill(dis.hDC, &dis.rcItem, theme::window_bg());
        if checked {
            theme::round_rect(
                dis.hDC,
                &box_rect,
                radius,
                if enabled {
                    theme::accent()
                } else {
                    theme::surface()
                },
                if enabled {
                    theme::accent()
                } else {
                    theme::border_soft()
                },
            );
            theme::checkmark(
                dis.hDC,
                left + box_size / 2,
                top + box_size / 2,
                box_size - win32::scale(6, dpi),
                if enabled {
                    theme::accent_text()
                } else {
                    theme::text_disabled()
                },
            );
        } else {
            theme::round_rect(
                dis.hDC,
                &box_rect,
                radius,
                theme::check_bg(),
                if !enabled {
                    theme::border_soft()
                } else if pressed {
                    theme::accent()
                } else {
                    theme::button_border()
                },
            );
        }

        let mut text_rect = dis.rcItem;
        text_rect.left = box_rect.right + win32::scale(9, dpi);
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
            let focus = RECT {
                left: dis.rcItem.left + 1,
                top: dis.rcItem.top + 1,
                right: dis.rcItem.right - 1,
                bottom: dis.rcItem.bottom - 1,
            };
            DrawFocusRect(dis.hDC, &focus);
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
            } else if id == LIST_PROCESSES {
                // Rows are toggled by the list subclass and keyboard.
            } else if code == BN_CLICKED {
                match id {
                    TAB_LAYOUTS => switch_page(app, PAGE_LAYOUTS),
                    TAB_AUTOCORRECT => switch_page(app, PAGE_AUTOCORRECT),
                    TAB_EXCEPTIONS => switch_page(app, PAGE_EXCEPTIONS),
                    TAB_MORE => switch_page(app, PAGE_MORE),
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
                    BTN_MANUAL_KEY => begin_action_capture(app, ActionKey::Manual),
                    BTN_UNDO_KEY => begin_action_capture(app, ActionKey::Undo),
                    BTN_SUSPEND_KEY => begin_action_capture(app, ActionKey::Suspend),
                    BTN_SEL_LAYOUT_KEY => begin_action_capture(app, ActionKey::SelectionLayout),
                    BTN_SEL_CASE_KEY => begin_action_capture(app, ActionKey::SelectionCase),
                    BTN_SEL_TRANSLIT_KEY => begin_action_capture(app, ActionKey::SelectionTranslit),
                    _ => {}
                }
            } else if code == EN_KILLFOCUS
                && matches!(
                    id,
                    EDIT_PAUSE | EDIT_UNDO | EDIT_REPO | EDIT_EXCEPTION_WORDS
                )
            {
                apply_text_edits(app);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            unsafe {
                SetBkColor(hdc, theme::window_bg());
                SetTextColor(hdc, theme::text());
            }
            theme::window_brush() as isize
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            unsafe {
                SetBkColor(hdc, theme::surface());
                SetTextColor(hdc, theme::text());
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
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u32 == WA_INACTIVE && app.capture_active {
                app.cancel_capture();
                app.set_status("Назначение отменено: окно потеряло фокус.", false);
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
