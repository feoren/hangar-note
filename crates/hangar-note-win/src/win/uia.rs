//! UI Automation for self-drawn controls: one window is a fragment root, every control it draws
//! is a fragment with its own `IRawElementProviderSimple`.
//!
//! A window that draws controls implements `AccessibleHost` and returns it from
//! `WindowHandler::accessible`; the window procedure (`window.rs`) then answers `WM_GETOBJECT`
//! with the root provider of this module. The providers hold no state of the window: every call
//! asks the window through `WM_UIA_QUERY`, a `SendMessageW` to the window's own thread. That keeps
//! the window's `RefCell` state on its thread whatever thread UI Automation calls the providers
//! on, and a control that is gone is reported as "element not available" instead of being read
//! from a stale copy.

// The UI Automation constants keep their Windows names, also where they are match patterns.
#![allow(non_upper_case_globals)]

use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

use windows::core::{implement, Error, IUnknownImpl, Interface, Result, HRESULT};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::{
    IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderFragment,
    IRawElementProviderFragmentRoot, IRawElementProviderFragmentRoot_Impl,
    IRawElementProviderFragment_Impl, IRawElementProviderSimple, IRawElementProviderSimple_Impl,
    NavigateDirection, NavigateDirection_FirstChild, NavigateDirection_LastChild,
    NavigateDirection_NextSibling, NavigateDirection_Parent, NavigateDirection_PreviousSibling,
    ProviderOptions, ProviderOptions_ServerSideProvider, UIA_AutomationFocusChangedEventId,
    UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
    UIA_HasKeyboardFocusPropertyId, UIA_InvokePatternId, UIA_Invoke_InvokedEventId,
    UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_NamePropertyId, UiaAppendRuntimeId,
    UiaClientsAreListening, UiaDisconnectProvider, UiaHostProviderFromHwnd,
    UiaRaiseAutomationEvent, UiaRaiseAutomationPropertyChangedEvent, UiaRect,
    UiaReturnRawElementProvider, UiaRootObjectId, UIA_CONTROLTYPE_ID, UIA_EVENT_ID,
    UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED, UIA_PATTERN_ID, UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_APP};

use super::window::{uia_root, Window, WindowState};

/// Asks a window for its controls; `wParam` is the process's cookie, `lParam` a `*mut Query`.
pub(crate) const WM_UIA_QUERY: u32 = WM_APP + 0x3a0;

/// The kinds of control this module can describe so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlType {
    Button,
}

impl ControlType {
    fn id(self) -> UIA_CONTROLTYPE_ID {
        match self {
            ControlType::Button => UIA_ButtonControlTypeId,
        }
    }

    fn pattern(self) -> UIA_PATTERN_ID {
        match self {
            ControlType::Button => UIA_InvokePatternId,
        }
    }
}

/// One self-drawn control as UI Automation sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Unique within the window and stable while the control exists; never 0.
    pub id: u32,
    pub control: ControlType,
    /// What a screen reader says; the visible label or a fuller text.
    pub name: String,
    /// Stable across languages, for tests and tools.
    pub automation_id: String,
    /// In client pixels of the window.
    pub rect: RECT,
    pub enabled: bool,
    /// Whether this control has the window's keyboard focus and the window has the system's.
    pub focused: bool,
}

/// What a window with self-drawn controls tells UI Automation. Called on the window's thread.
pub trait AccessibleHost {
    /// The controls in reading order.
    fn elements(&self, window: Window) -> Vec<Element>;
    /// Activates a control as a click would; `false` if it is gone or disabled.
    fn invoke(&self, window: Window, id: u32) -> bool;
    /// Moves the window's keyboard focus to a control; `false` if it cannot take it.
    fn focus(&self, window: Window, id: u32) -> bool;
}

/// Tells listening clients that the keyboard focus moved to a control.
pub fn raise_focus_changed(window: Window, id: u32) {
    raise_event(window, id, UIA_AutomationFocusChangedEventId);
}

/// Tells listening clients that a control was invoked.
pub fn raise_invoked(window: Window, id: u32) {
    raise_event(window, id, UIA_Invoke_InvokedEventId);
}

/// Tells listening clients that a control's name changed (a label that counts, for example).
pub fn raise_name_changed(window: Window, id: u32, old: &str, new: &str) {
    if let Some(element) = listening_element(window, id) {
        let (old, new) = (VARIANT::from(old), VARIANT::from(new));
        // SAFETY: a valid provider; both values live through the call, which copies them.
        let _ = unsafe {
            UiaRaiseAutomationPropertyChangedEvent(&element, UIA_NamePropertyId, &old, &new)
        };
    }
}

fn raise_event(window: Window, id: u32, event: UIA_EVENT_ID) {
    if let Some(element) = listening_element(window, id) {
        // SAFETY: a valid provider and a known event ID.
        let _ = unsafe { UiaRaiseAutomationEvent(&element, event) };
    }
}

/// A provider for a control, if a client is listening and has asked for the window's root.
fn listening_element(window: Window, id: u32) -> Option<IRawElementProviderSimple> {
    // SAFETY: no arguments.
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return None;
    }
    let root: IRawElementProviderFragmentRoot = uia_root(window)?.cast().ok()?;
    Some(
        ElementProvider {
            hwnd: window.hwnd(),
            id,
            root,
        }
        .into(),
    )
}

pub(crate) fn on_get_object(
    state: &WindowState,
    window: Window,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    // The object ID is a 32-bit value; the upper half of lParam is not part of it.
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    state.handler.accessible()?;
    let root = state
        .uia_root
        .borrow_mut()
        .get_or_insert_with(|| {
            RootProvider {
                hwnd: window.hwnd(),
            }
            .into()
        })
        .clone();
    // SAFETY: the arguments of this WM_GETOBJECT and a valid provider; UI Automation takes its
    // own reference.
    Some(unsafe { UiaReturnRawElementProvider(window.hwnd(), wparam, lparam, &root) })
}

pub(crate) fn on_destroy(state: &WindowState, window: Window) {
    let root = state.uia_root.borrow_mut().take();
    if let Some(root) = root {
        // SAFETY: the documented way to tell UI Automation that the window's providers are gone:
        // a null provider for this window, then the root disconnected.
        unsafe {
            UiaReturnRawElementProvider(
                window.hwnd(),
                WPARAM(0),
                LPARAM(0),
                None::<&IRawElementProviderSimple>,
            );
            let _ = UiaDisconnectProvider(&root);
        }
    }
}

/// A secret of this process, so `WM_UIA_QUERY` with a pointer in `lParam` is only ever answered
/// for this module's own calls; another program cannot know it.
fn cookie() -> usize {
    static COOKIE: OnceLock<usize> = OnceLock::new();
    *COOKIE.get_or_init(|| {
        // `RandomState` is seeded from the operating system's random source.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        (h.finish() as usize) | 1
    })
}

enum Query {
    Elements(Vec<Element>),
    Invoke(u32, bool),
    Focus(u32, bool),
}

pub(crate) fn on_query(
    host: Option<&dyn AccessibleHost>,
    window: Window,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    if wparam.0 != cookie() || lparam.0 == 0 {
        return None;
    }
    let host = host?;
    // SAFETY: only `ask` below sends WM_UIA_QUERY with this process's cookie, and it passes a
    // pointer to a `Query` on its stack that stays valid until its SendMessageW returns, which
    // happens only after this handler has finished.
    let query = unsafe { &mut *(lparam.0 as *mut Query) };
    match query {
        Query::Elements(list) => *list = host.elements(window),
        Query::Invoke(id, done) => *done = host.invoke(window, *id),
        Query::Focus(id, done) => *done = host.focus(window, *id),
    }
    Some(LRESULT(1))
}

/// Sends a query to the window's thread and waits for the answer. `SendMessageW`, not the timeout
/// variant: after a timeout the message would still be delivered later, with a pointer to a
/// `Query` that no longer exists.
fn ask(hwnd: HWND, mut query: Query) -> Result<Query> {
    // SAFETY: `query` lives on this stack until the call returns; the receiver touches it only
    // while the call is blocked (see `on_query`).
    let answered = unsafe {
        SendMessageW(
            hwnd,
            WM_UIA_QUERY,
            Some(WPARAM(cookie())),
            Some(LPARAM(&mut query as *mut Query as isize)),
        )
    };
    if answered.0 != 1 {
        return Err(not_available());
    }
    Ok(query)
}

fn elements_of(hwnd: HWND) -> Result<Vec<Element>> {
    match ask(hwnd, Query::Elements(Vec::new()))? {
        Query::Elements(list) => Ok(list),
        _ => Err(not_available()),
    }
}

fn not_available() -> Error {
    Error::from(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

/// An empty result for an interface pointer: `S_OK` with null, as COM expects for "none".
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn element_provider(
    hwnd: HWND,
    id: u32,
    root: IRawElementProviderFragmentRoot,
) -> IRawElementProviderFragment {
    ElementProvider { hwnd, id, root }.into()
}

/// The provider of the window itself. Name, bounds and runtime ID come from the host provider
/// that UI Automation has for every window; this one adds the children.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct RootProvider {
    hwnd: HWND,
}

impl IRawElementProviderSimple_Impl for RootProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<windows::core::IUnknown> {
        none()
    }

    fn GetPropertyValue(&self, _property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: the handle of the window this provider belongs to.
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for RootProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let list = elements_of(self.hwnd)?;
        let pick = match direction {
            NavigateDirection_FirstChild => list.first(),
            NavigateDirection_LastChild => list.last(),
            _ => None,
        };
        match pick {
            Some(e) => Ok(element_provider(self.hwnd, e.id, self.to_interface())),
            None => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // The host provider supplies the window's runtime ID.
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // The host provider supplies the window's bounds.
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for RootProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let point = Window::from_hwnd(self.hwnd).screen_to_client(x as i32, y as i32);
        let hit = elements_of(self.hwnd)?.into_iter().find(|e| {
            point.x >= e.rect.left
                && point.x < e.rect.right
                && point.y >= e.rect.top
                && point.y < e.rect.bottom
        });
        match hit {
            Some(e) => Ok(element_provider(self.hwnd, e.id, self.to_interface())),
            // Null means the point is on the root itself.
            None => none(),
        }
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match elements_of(self.hwnd)?.into_iter().find(|e| e.focused) {
            Some(e) => Ok(element_provider(self.hwnd, e.id, self.to_interface())),
            None => none(),
        }
    }
}

/// The provider of one self-drawn control.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider
)]
struct ElementProvider {
    hwnd: HWND,
    id: u32,
    root: IRawElementProviderFragmentRoot,
}

impl ElementProvider {
    fn info(&self) -> Result<Element> {
        elements_of(self.hwnd)?
            .into_iter()
            .find(|e| e.id == self.id)
            .ok_or_else(not_available)
    }

    fn sibling(&self, step: isize) -> Result<IRawElementProviderFragment> {
        let list = elements_of(self.hwnd)?;
        let index = list
            .iter()
            .position(|e| e.id == self.id)
            .ok_or_else(not_available)?;
        match index.checked_add_signed(step).and_then(|i| list.get(i)) {
            Some(e) => Ok(element_provider(self.hwnd, e.id, self.root.clone())),
            None => none(),
        }
    }
}

impl IRawElementProviderSimple_Impl for ElementProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<windows::core::IUnknown> {
        if pattern == self.info()?.control.pattern() {
            let invoke: IInvokeProvider = self.to_interface();
            return Ok(invoke.into());
        }
        none()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let e = self.info()?;
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(e.control.id().0),
            UIA_NamePropertyId => VARIANT::from(e.name.as_str()),
            UIA_AutomationIdPropertyId => VARIANT::from(e.automation_id.as_str()),
            UIA_IsEnabledPropertyId => VARIANT::from(e.enabled),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(e.enabled),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(e.focused),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // Only the root is hosted by a window.
        none()
    }
}

impl IRawElementProviderFragment_Impl for ElementProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        match direction {
            NavigateDirection_Parent => self.root.cast(),
            NavigateDirection_NextSibling => self.sibling(1),
            NavigateDirection_PreviousSibling => self.sibling(-1),
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        runtime_id(self.id)
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = Window::from_hwnd(self.hwnd).client_to_screen(self.info()?.rect);
        Ok(UiaRect {
            left: f64::from(r.left),
            top: f64::from(r.top),
            width: f64::from(r.right - r.left),
            height: f64::from(r.bottom - r.top),
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        match ask(self.hwnd, Query::Focus(self.id, false))? {
            Query::Focus(_, true) => Ok(()),
            _ => Err(Error::from(HRESULT(UIA_E_ELEMENTNOTENABLED as i32))),
        }
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.root.clone())
    }
}

impl IInvokeProvider_Impl for ElementProvider_Impl {
    fn Invoke(&self) -> Result<()> {
        match ask(self.hwnd, Query::Invoke(self.id, false))? {
            Query::Invoke(_, true) => Ok(()),
            _ => Err(Error::from(HRESULT(UIA_E_ELEMENTNOTENABLED as i32))),
        }
    }
}

/// `[UiaAppendRuntimeId, id]`: UI Automation prefixes the window's own runtime ID, so the ID is
/// unique across windows.
fn runtime_id(id: u32) -> Result<*mut SAFEARRAY> {
    // SAFETY: creates a one-dimensional array of two 32-bit integers.
    let array = unsafe { SafeArrayCreateVector(VT_I4, 0, 2) };
    if array.is_null() {
        return Err(Error::from_thread());
    }
    for (index, value) in [(0i32, UiaAppendRuntimeId as i32), (1, id as i32)] {
        // SAFETY: `array` holds two VT_I4 elements, `index` is 0 or 1 and `value` is an i32 that
        // the call copies.
        let put = unsafe { SafeArrayPutElement(array, &index, &value as *const i32 as *const _) };
        if let Err(e) = put {
            // SAFETY: the array was created above and is not handed out.
            let _ = unsafe { SafeArrayDestroy(array) };
            return Err(e);
        }
    }
    Ok(array)
}
