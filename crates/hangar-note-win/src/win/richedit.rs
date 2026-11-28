//! The RichEdit control (`Msftedit.dll`, class `RICHEDIT50W`) as a typed child window: its
//! messages, its Text Object Model (`ITextDocument`) and the OLE callback that keeps pasted and
//! dropped data plain text. What the editor does with it lives in `win::editor`.
//!
//! Positions are RichEdit character positions, UTF-16 code units with `\r` as the one-unit
//! paragraph end, the same numbers the core's text logic counts in an LF text.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::{implement, w, Interface, Result, BOOL, BSTR, GUID, PCWSTR};
use windows::Win32::Foundation::{
    E_FAIL, E_NOTIMPL, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, S_OK, WPARAM,
};
use windows::Win32::System::Com::StructuredStorage::IStorage;
use windows::Win32::System::Com::{
    CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::Ole::{
    IOleInPlaceFrame, IOleInPlaceUIWindow, IOleObject, CF_UNICODETEXT, DROPEFFECT,
    OLEINPLACEFRAMEINFO,
};
use windows::Win32::System::SystemServices::{MODIFIERKEYS_FLAGS, RECO_FLAGS};
use windows::Win32::UI::Accessibility::{
    CAccPropServices, IAccPropServices, Name_Property_GUID, PROPID_ACC_NAME,
};
use windows::Win32::UI::Controls::RichEdit::{
    tomResume, tomSelStartActive, tomSuspend, IRichEditOleCallback, IRichEditOleCallback_Impl,
    ITextDocument, ITextFont, ITextRange, CHARRANGE, EM_AUTOURLDETECT, EM_EXLIMITTEXT,
    EM_GETLANGOPTIONS, EM_GETOLEINTERFACE, EM_GETTEXTEX, EM_GETTEXTLENGTHEX, EM_REDO,
    EM_SETBKGNDCOLOR, EM_SETEDITSTYLE, EM_SETEVENTMASK, EM_SETLANGOPTIONS, EM_SETOLECALLBACK,
    EM_SETTYPOGRAPHYOPTIONS, EM_STOPGROUPTYPING, ENM_CHANGE, ENM_SELCHANGE, GETTEXTEX,
    GETTEXTLENGTHEX, GTL_NUMCHARS, GTL_PRECISE, GT_DEFAULT, IMF_SPELLCHECKING, MSFTEDIT_CLASS,
    RICH_EDIT_GET_CONTEXT_MENU_SEL_TYPE, SES_CTFALLOWPROOFING, SES_USECTF, TO_ADVANCEDTYPOGRAPHY,
};
use windows::Win32::UI::Controls::{
    EM_CANUNDO, EM_CHARFROMPOS, EM_EMPTYUNDOBUFFER, EM_GETRECT, EM_POSFROMCHAR, EM_SCROLLCARET,
    EM_SETREADONLY, EM_SETRECT, EM_UNDO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MoveWindow, SendMessageW, CHILDID_SELF, ES_AUTOVSCROLL,
    ES_MULTILINE, HMENU, OBJID_CLIENT, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_CLIPSIBLINGS,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use super::window::Window;
use crate::theme::Color;

/// UTF-16 as the code page of `EM_GETTEXTEX` and `EM_GETTEXTLENGTHEX`.
const CP_UTF16: u32 = 1200;

/// Loads `Msftedit.dll` once; RichEdit 4.1 and later register `RICHEDIT50W` when it loads. The
/// library stays loaded for the life of the process.
fn load_library() -> Result<()> {
    static LOADED: OnceLock<std::result::Result<(), windows::core::Error>> = OnceLock::new();
    LOADED
        // SAFETY: a constant library name; the module handle is deliberately never freed.
        .get_or_init(|| unsafe { LoadLibraryW(w!("Msftedit.dll")) }.map(|_| ()))
        .clone()
}

/// The editor control. Its methods are meant for the thread that created it.
pub struct RichEdit {
    hwnd: HWND,
    doc: ITextDocument,
    /// Kept for the control's life; the control holds a reference of its own as well.
    _callback: IRichEditOleCallback,
    accessible: Option<IAccPropServices>,
}

impl RichEdit {
    /// Creates the control as a visible child of `parent`, multi-line, wrapping at its width,
    /// with a vertical scroll bar, set up as a plain Markdown editor: no automatic URLs, plain
    /// text paste, spell checking on, change and selection notifications to the parent.
    pub fn create(parent: Window, id: u16, text_limit: usize) -> Result<RichEdit> {
        load_library()?;
        // WS_CLIPSIBLINGS: the sticky note's menu and its Paper formatting bar are windows over
        // the editor; without it the editor would paint over them.
        let style = WS_CHILD
            | WS_CLIPSIBLINGS
            | WS_VISIBLE
            | WS_VSCROLL
            | WS_TABSTOP
            | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
        // SAFETY: the class name is a constant, the parent a live window of this thread; the id
        // goes in the menu parameter as child windows take it.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                MSFTEDIT_CLASS,
                PCWSTR::null(),
                style,
                0,
                0,
                0,
                0,
                Some(parent.hwnd()),
                Some(HMENU(usize::from(id) as *mut c_void)),
                None,
                None,
            )
        }?;
        let doc = match document(hwnd) {
            Ok(doc) => doc,
            Err(e) => {
                // SAFETY: the window was created above and nothing else refers to it yet.
                let _ = unsafe { DestroyWindow(hwnd) };
                return Err(e);
            }
        };
        let callback: IRichEditOleCallback = PlainTextOnly.into();
        let edit = RichEdit {
            hwnd,
            doc,
            _callback: callback.clone(),
            accessible: None,
        };
        edit.send(EM_EXLIMITTEXT, 0, text_limit as isize);
        edit.send(EM_AUTOURLDETECT, 0, 0);
        edit.send(
            EM_SETTYPOGRAPHYOPTIONS,
            TO_ADVANCEDTYPOGRAPHY as usize,
            TO_ADVANCEDTYPOGRAPHY as isize,
        );
        // Spell checking: the text services framework with proofing, then the flag itself
        // ([[native-ui-measurement]] verified both flags stick).
        let proofing = SES_USECTF | SES_CTFALLOWPROOFING;
        edit.send(EM_SETEDITSTYLE, proofing as usize, proofing as isize);
        let lang = edit.send(EM_GETLANGOPTIONS, 0, 0).0 as u32;
        edit.send(EM_SETLANGOPTIONS, 0, (lang | IMF_SPELLCHECKING) as isize);
        // The callback is a live COM object; RichEdit takes its own reference and releases it
        // when the control is destroyed.
        edit.send(EM_SETOLECALLBACK, 0, callback.as_raw() as isize);
        edit.send(EM_SETEVENTMASK, 0, (ENM_CHANGE | ENM_SELCHANGE) as isize);
        Ok(edit)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn window(&self) -> Window {
        Window::from_hwnd(self.hwnd)
    }

    pub fn doc(&self) -> &ITextDocument {
        &self.doc
    }

    /// Sends a message to the control. Private on purpose: a parameter may be a pointer, which
    /// only the callers in this module guarantee to be valid.
    fn send(&self, msg: u32, wparam: usize, lparam: isize) -> LRESULT {
        // SAFETY: the parameters carry no pointers, or pointers to locals that outlive the call
        // in the callers of this module; the handle is the control's own.
        unsafe { SendMessageW(self.hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }
    }

    /// The whole text as RichEdit holds it, `\r` between paragraphs, without the final one.
    pub fn text_units(&self) -> Vec<u16> {
        let length = GETTEXTLENGTHEX {
            flags: GTL_NUMCHARS | GTL_PRECISE,
            codepage: CP_UTF16,
        };
        let len = self
            .send(
                EM_GETTEXTLENGTHEX,
                &length as *const GETTEXTLENGTHEX as usize,
                0,
            )
            .0
            .max(0) as usize;
        let mut buffer = vec![0u16; len + 1];
        let request = GETTEXTEX {
            cb: (buffer.len() * 2) as u32,
            flags: GT_DEFAULT,
            codepage: CP_UTF16,
            ..Default::default()
        };
        let copied = self
            .send(
                EM_GETTEXTEX,
                &request as *const GETTEXTEX as usize,
                buffer.as_mut_ptr() as isize,
            )
            .0
            .max(0) as usize;
        buffer.truncate(copied.min(len));
        buffer
    }

    /// Replaces `from..to` with `units` as plain text, one undo step (`ITextRange::SetText`, which
    /// never reads RTF, unlike `EM_SETTEXTEX` for a text that starts with `{\rtf`).
    pub fn replace(&self, from: usize, to: usize, units: &[u16]) -> Result<()> {
        let range = self.range(from, to)?;
        let text = BSTR::from_wide(units);
        // SAFETY: a live range of this control and a BSTR that outlives the call.
        unsafe { range.SetText(&text) }
    }

    /// A text range of the document, `from..to` clamped by RichEdit.
    pub fn range(&self, from: usize, to: usize) -> Result<ITextRange> {
        // SAFETY: the document belongs to this control; RichEdit clamps the positions.
        unsafe { self.doc.Range(clamp_i32(to), clamp_i32(from)) }
    }

    /// The selection as anchor and head (the end that moves), which `EM_EXGETSEL` cannot tell.
    pub fn selection(&self) -> (usize, usize) {
        // SAFETY: calls on the control's own selection object.
        let read = unsafe {
            self.doc.GetSelection().and_then(|sel| {
                let start = sel.GetStart()?;
                let end = sel.GetEnd()?;
                let flags = sel.GetFlags()?;
                Ok((start, end, flags))
            })
        };
        match read {
            Ok((start, end, flags)) => {
                let (start, end) = (start.max(0) as usize, end.max(0) as usize);
                if flags & tomSelStartActive.0 != 0 {
                    (end, start)
                } else {
                    (start, end)
                }
            }
            Err(_) => (0, 0),
        }
    }

    /// Selects `anchor..head` (head is where the caret blinks) and scrolls the caret into view.
    pub fn set_selection(&self, anchor: usize, head: usize) {
        // SAFETY: calls on the control's own selection object.
        let _ = unsafe {
            self.doc
                .GetSelection()
                .and_then(|sel| sel.SetRange(clamp_i32(anchor), clamp_i32(head)))
        };
        self.send(EM_SCROLLCARET, 0, 0);
    }

    /// Ends the current typing group, so the next change is an undo step of its own.
    pub fn stop_group_typing(&self) {
        self.send(EM_STOPGROUPTYPING, 0, 0);
    }

    /// Suspends or resumes the undo history (`ITextDocument::Undo(tomSuspend)`); formatting done
    /// in between is not recorded, so Ctrl+Z undoes typing and never the live styling.
    pub fn suspend_undo(&self, suspend: bool) {
        let what = if suspend { tomSuspend } else { tomResume };
        // SAFETY: a call on the control's own document.
        let _ = unsafe { self.doc.Undo(what.0) };
    }

    /// Stops or restarts repainting while many ranges change (`Freeze` and `Unfreeze` count).
    pub fn freeze(&self, frozen: bool) {
        // SAFETY: calls on the control's own document, paired by the caller.
        let _ = unsafe {
            if frozen {
                self.doc.Freeze()
            } else {
                self.doc.Unfreeze()
            }
        };
    }

    pub fn empty_undo(&self) {
        self.send(EM_EMPTYUNDOBUFFER, 0, 0);
    }

    pub fn can_undo(&self) -> bool {
        self.send(EM_CANUNDO, 0, 0).0 != 0
    }

    pub fn undo(&self) {
        self.send(EM_UNDO, 0, 0);
    }

    pub fn redo(&self) {
        self.send(EM_REDO, 0, 0);
    }

    pub fn set_read_only(&self, read_only: bool) {
        self.send(EM_SETREADONLY, usize::from(read_only), 0);
    }

    pub fn set_background(&self, color: Color) {
        self.send(EM_SETBKGNDCOLOR, 0, color.colorref() as isize);
    }

    /// Moves and sizes the control in the parent's client pixels.
    pub fn set_bounds(&self, rect: RECT) {
        // SAFETY: plain values on the control's own handle.
        let _ = unsafe {
            MoveWindow(
                self.hwnd,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                true,
            )
        };
    }

    /// The formatting rectangle: where text is laid out inside the control's client area.
    pub fn set_format_rect(&self, rect: RECT) {
        self.send(EM_SETRECT, 0, &rect as *const RECT as isize);
    }

    pub fn format_rect(&self) -> RECT {
        let mut rect = RECT::default();
        self.send(EM_GETRECT, 0, &mut rect as *mut RECT as isize);
        rect
    }

    /// The top left of the character at `cp` in client pixels (RichEdit 2.0 and later take a
    /// `POINTL` in `wParam`).
    pub fn pos_from_char(&self, cp: usize) -> POINT {
        let mut point = POINT::default();
        self.send(
            EM_POSFROMCHAR,
            &mut point as *mut POINT as usize,
            clamp_i32(cp) as isize,
        );
        point
    }

    /// The character nearest to a client point.
    pub fn char_from_pos(&self, x: i32, y: i32) -> usize {
        let point = POINT { x, y };
        self.send(EM_CHARFROMPOS, 0, &point as *const POINT as isize)
            .0
            .max(0) as usize
    }

    /// The accessible name screen readers announce for the control, set through dynamic
    /// annotation (`IAccPropServices`) for both UI Automation and MSAA clients; RichEdit itself
    /// has no label, and its window text is the note's content.
    pub fn set_accessible_name(&mut self, name: &str) -> Result<()> {
        if self.accessible.is_none() {
            // SAFETY: an in-process COM object; OLE is initialized on this thread by the host.
            self.accessible =
                Some(unsafe { CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER) }?);
        }
        let Some(services) = &self.accessible else {
            return Ok(());
        };
        let text = super::wide(name);
        for property in [Name_Property_GUID, PROPID_ACC_NAME] {
            // SAFETY: the handle is the control's own; the string outlives the call, which
            // copies it.
            unsafe {
                services.SetHwndPropStr(
                    self.hwnd,
                    OBJID_CLIENT.0 as u32,
                    CHILDID_SELF,
                    property,
                    PCWSTR(text.as_ptr()),
                )
            }?;
        }
        Ok(())
    }

    /// Gives the control a new accessible name (the language changed), through the annotation
    /// service of the first [`RichEdit::set_accessible_name`]; without one, nothing changes.
    pub fn rename_accessible(&self, name: &str) -> Result<()> {
        let Some(services) = &self.accessible else {
            return Ok(());
        };
        let text = super::wide(name);
        for property in [Name_Property_GUID, PROPID_ACC_NAME] {
            // SAFETY: as in `set_accessible_name`.
            unsafe {
                services.SetHwndPropStr(
                    self.hwnd,
                    OBJID_CLIENT.0 as u32,
                    CHILDID_SELF,
                    property,
                    PCWSTR(text.as_ptr()),
                )
            }?;
        }
        Ok(())
    }

    /// The DPI RichEdit converts points with: its device context's `LOGPIXELSY`.
    pub fn control_dpi(&self) -> u32 {
        use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSY};
        // SAFETY: the window's own DC, released right after the query.
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            if dc.is_invalid() {
                return 96;
            }
            let dpi = GetDeviceCaps(Some(dc), LOGPIXELSY);
            ReleaseDC(Some(self.hwnd), dc);
            u32::try_from(dpi).ok().filter(|&d| d > 0).unwrap_or(96)
        }
    }

    /// A font object with every property undefined, ready to describe one look; applied with
    /// `ITextRange::SetFont`, only the properties set on it change.
    pub fn blank_font(&self) -> Result<ITextFont> {
        use windows::Win32::UI::Controls::RichEdit::tomUndefined;
        // SAFETY: calls on the control's own document and the objects it returns.
        unsafe {
            let font = self.doc.Range(0, 0)?.GetFont()?.GetDuplicate()?;
            font.Reset(tomUndefined)?;
            Ok(font)
        }
    }

    /// Clears the annotations of [`RichEdit::set_accessible_name`]. The editor calls it on the
    /// control's `WM_DESTROY`, while the handle is still valid, so nothing stays annotated on a
    /// handle Windows may reuse; dropping tries once more and fails harmlessly.
    pub fn clear_accessible_name(&self) {
        if let Some(services) = &self.accessible {
            let props = [Name_Property_GUID, PROPID_ACC_NAME];
            // SAFETY: clears the annotations set in `set_accessible_name`; a gone window only
            // makes the call fail.
            let _ = unsafe {
                services.ClearHwndProps(self.hwnd, OBJID_CLIENT.0 as u32, CHILDID_SELF, &props)
            };
        }
    }
}

impl Drop for RichEdit {
    fn drop(&mut self) {
        self.clear_accessible_name();
    }
}

fn clamp_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The control's Text Object Model.
fn document(hwnd: HWND) -> Result<ITextDocument> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: EM_GETOLEINTERFACE writes an AddRef'd IRichEditOle pointer into `raw`, a local.
    unsafe {
        SendMessageW(
            hwnd,
            EM_GETOLEINTERFACE,
            None,
            Some(LPARAM(&mut raw as *mut *mut c_void as isize)),
        )
    };
    if raw.is_null() {
        return Err(E_FAIL.into());
    }
    // SAFETY: `raw` is an owned reference to a COM object, which `from_raw` takes over.
    let unknown = unsafe { windows::core::IUnknown::from_raw(raw) };
    unknown.cast::<ITextDocument>()
}

/// Accepts only text from the clipboard and from drag and drop, so a paste from a browser or a
/// word processor brings neither RTF formatting nor pictures into the Markdown text. RichEdit
/// asks `QueryAcceptData` before every paste and drop and uses the format it is told.
#[implement(IRichEditOleCallback)]
struct PlainTextOnly;

impl IRichEditOleCallback_Impl for PlainTextOnly_Impl {
    fn GetNewStorage(&self) -> Result<IStorage> {
        // No storage, so no embedded object can be created.
        Err(E_NOTIMPL.into())
    }

    fn GetInPlaceContext(
        &self,
        _frame: windows::core::OutRef<IOleInPlaceFrame>,
        _doc: windows::core::OutRef<IOleInPlaceUIWindow>,
        _info: *mut OLEINPLACEFRAMEINFO,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ShowContainerUI(&self, _show: BOOL) -> Result<()> {
        Ok(())
    }

    fn QueryInsertObject(
        &self,
        _clsid: *mut GUID,
        _storage: windows::core::Ref<IStorage>,
        _cp: i32,
    ) -> Result<()> {
        Err(E_FAIL.into())
    }

    fn DeleteObject(&self, _object: windows::core::Ref<IOleObject>) -> Result<()> {
        Ok(())
    }

    fn QueryAcceptData(
        &self,
        data: windows::core::Ref<IDataObject>,
        format: *mut u16,
        _reco: RECO_FLAGS,
        _really: BOOL,
        _metafile: HGLOBAL,
    ) -> Result<()> {
        let Some(data) = data.as_ref() else {
            return Err(E_FAIL.into());
        };
        let text = FORMATETC {
            cfFormat: CF_UNICODETEXT.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: a live data object RichEdit hands over for this call; `text` is a local.
        if unsafe { data.QueryGetData(&text) } != S_OK {
            return Err(E_FAIL.into());
        }
        if !format.is_null() {
            // SAFETY: RichEdit passes a pointer to the clipboard format it will use.
            unsafe { *format = CF_UNICODETEXT.0 };
        }
        Ok(())
    }

    fn ContextSensitiveHelp(&self, _enter: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetClipboardData(
        &self,
        _range: *mut CHARRANGE,
        _reco: u32,
        _data: windows::core::OutRef<IDataObject>,
    ) -> Result<()> {
        // RichEdit's own clipboard data.
        Err(E_NOTIMPL.into())
    }

    fn GetDragDropEffect(
        &self,
        _drag: BOOL,
        _keys: MODIFIERKEYS_FLAGS,
        _effect: *mut DROPEFFECT,
    ) -> Result<()> {
        Ok(())
    }

    fn GetContextMenu(
        &self,
        _kind: RICH_EDIT_GET_CONTEXT_MENU_SEL_TYPE,
        _object: windows::core::Ref<IOleObject>,
        _range: *mut CHARRANGE,
        _menu: *mut HMENU,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
