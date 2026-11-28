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
//!
//! A control is a button (Invoke), a switch or a check item (Toggle), a radio entry (SelectionItem)
//! or a plain text; a window can name its own role (a menu, a toolbar) for its root. Messages that
//! a screen reader should hear at once are raised as notifications (`UiaRaiseNotificationEvent`,
//! Windows 10 1709 and later) and carry their live setting.

// The UI Automation constants keep their Windows names, also where they are match patterns.
#![allow(non_upper_case_globals)]

use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

use windows::core::{implement, Error, IUnknownImpl, Interface, Result, BOOL, BSTR, HRESULT};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::{
    IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderFragment,
    IRawElementProviderFragmentRoot, IRawElementProviderFragmentRoot_Impl,
    IRawElementProviderFragment_Impl, IRawElementProviderSimple, IRawElementProviderSimple_Impl,
    ISelectionItemProvider, ISelectionItemProvider_Impl, IToggleProvider, IToggleProvider_Impl,
    NavigateDirection, NavigateDirection_FirstChild, NavigateDirection_LastChild,
    NavigateDirection_NextSibling, NavigateDirection_Parent, NavigateDirection_PreviousSibling,
    NotificationKind_Other, NotificationProcessing_ImportantMostRecent,
    NotificationProcessing_MostRecent, ProviderOptions, ProviderOptions_ServerSideProvider,
    ToggleState, ToggleState_Off, ToggleState_On, UIA_AutomationFocusChangedEventId,
    UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
    UIA_GroupControlTypeId, UIA_HasKeyboardFocusPropertyId, UIA_ImageControlTypeId,
    UIA_InvokePatternId, UIA_Invoke_InvokedEventId, UIA_IsContentElementPropertyId,
    UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId,
    UIA_LiveSettingPropertyId, UIA_MenuControlTypeId, UIA_MenuItemControlTypeId,
    UIA_NamePropertyId, UIA_RadioButtonControlTypeId, UIA_SelectionItemIsSelectedPropertyId,
    UIA_SelectionItemPatternId, UIA_TextControlTypeId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ToolBarControlTypeId, UiaAppendRuntimeId,
    UiaClientsAreListening, UiaDisconnectProvider, UiaHostProviderFromHwnd,
    UiaRaiseAutomationEvent, UiaRaiseAutomationPropertyChangedEvent, UiaRaiseNotificationEvent,
    UiaRect, UiaReturnRawElementProvider, UiaRootObjectId, UIA_CONTROLTYPE_ID, UIA_EVENT_ID,
    UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED, UIA_PATTERN_ID, UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_APP};

use super::window::{uia_root, Window, WindowState};

/// Asks a window for its controls; `wParam` is the process's cookie, `lParam` a `*mut Query`.
pub(crate) const WM_UIA_QUERY: u32 = WM_APP + 0x3a0;

/// The kinds of control this module can describe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlType {
    Button,
    MenuItem,
    RadioButton,
    Text,
    Group,
    Image,
    /// For a window's root only.
    Menu,
    /// For a window's root only.
    ToolBar,
}

impl ControlType {
    fn id(self) -> UIA_CONTROLTYPE_ID {
        match self {
            ControlType::Button => UIA_ButtonControlTypeId,
            ControlType::MenuItem => UIA_MenuItemControlTypeId,
            ControlType::RadioButton => UIA_RadioButtonControlTypeId,
            ControlType::Text => UIA_TextControlTypeId,
            ControlType::Group => UIA_GroupControlTypeId,
            ControlType::Image => UIA_ImageControlTypeId,
            ControlType::Menu => UIA_MenuControlTypeId,
            ControlType::ToolBar => UIA_ToolBarControlTypeId,
        }
    }
}

/// What a control does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Nothing: a text or a picture.
    None,
    /// Pressed as a button (Invoke).
    Invoke,
    /// A switch or a check item that is on or off (Toggle).
    Toggle(bool),
    /// One entry of a radio group, chosen or not (SelectionItem).
    Select(bool),
}

/// How a screen reader is told of a control that appears (`aria-live`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    /// After what it reads (`role="status"`).
    Polite,
    /// At once (`role="alert"`).
    Assertive,
}

/// One self-drawn control as UI Automation sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Unique within the window and stable while the control exists; never 0.
    pub id: u32,
    pub control: ControlType,
    pub action: Action,
    /// What a screen reader says; the visible label or a fuller text.
    pub name: String,
    /// Stable across languages, for tests and tools.
    pub automation_id: String,
    /// In client pixels of the window.
    pub rect: RECT,
    pub enabled: bool,
    /// Whether this control has the window's keyboard focus and the window has the system's.
    pub focused: bool,
    /// Whether it takes the keyboard focus at all (the formatting bar's buttons never do).
    pub focusable: bool,
    pub live: Option<Live>,
}

impl Element {
    /// A button, enabled and focusable, without a live setting.
    pub fn button(id: u32, name: String, automation_id: String, rect: RECT) -> Element {
        Element {
            id,
            control: ControlType::Button,
            action: Action::Invoke,
            name,
            automation_id,
            rect,
            enabled: true,
            focused: false,
            focusable: true,
            live: None,
        }
    }
}

/// What a window's root says of itself besides what its window handle gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootInfo {
    pub control: ControlType,
    pub name: String,
}

/// What a window with self-drawn controls tells UI Automation. Called on the window's thread.
pub trait AccessibleHost {
    /// The controls in reading order.
    fn elements(&self, window: Window) -> Vec<Element>;
    /// Activates a control as a click would (presses, toggles or chooses it); `false` if it is
    /// gone or disabled.
    fn invoke(&self, window: Window, id: u32) -> bool;
    /// Moves the window's keyboard focus to a control; `false` if it cannot take it.
    fn focus(&self, window: Window, id: u32) -> bool;
    /// The role and name of the window itself; `None` leaves both to its window handle.
    fn root(&self, _window: Window) -> Option<RootInfo> {
        None
    }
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

/// Tells listening clients that a switch or a check item changed its state.
pub fn raise_toggled(window: Window, id: u32, on: bool) {
    if let Some(element) = listening_element(window, id) {
        let (old, new) = (
            VARIANT::from(toggle_state(!on).0),
            VARIANT::from(toggle_state(on).0),
        );
        // SAFETY: a valid provider; both values live through the call, which copies them.
        let _ = unsafe {
            UiaRaiseAutomationPropertyChangedEvent(
                &element,
                UIA_ToggleToggleStatePropertyId,
                &old,
                &new,
            )
        };
    }
}

/// Has a screen reader say `text` of the control `id` (a message that appeared): an alert
/// (`assertive`) interrupts what it reads, a status waits for it.
pub fn raise_notification(window: Window, id: u32, text: &str, assertive: bool) {
    if let Some(element) = listening_element(window, id) {
        let processing = if assertive {
            NotificationProcessing_ImportantMostRecent
        } else {
            NotificationProcessing_MostRecent
        };
        let (text, activity) = (BSTR::from(text), BSTR::from("hangar-note.sticky.message"));
        // SAFETY: a valid provider and two strings that live through the call.
        let _ = unsafe {
            UiaRaiseNotificationEvent(
                &element,
                NotificationKind_Other,
                processing,
                &text,
                &activity,
            )
        };
    }
}

fn toggle_state(on: bool) -> ToggleState {
    if on {
        ToggleState_On
    } else {
        ToggleState_Off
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
    Root(Option<RootInfo>),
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
        Query::Root(info) => *info = host.root(window),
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

fn not_enabled() -> Error {
    Error::from(HRESULT(UIA_E_ELEMENTNOTENABLED as i32))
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

/// The provider of the window itself. Bounds and runtime ID come from the host provider that UI
/// Automation has for every window, name and role too unless the window names its own; this one
/// adds the children.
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

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        if property != UIA_ControlTypePropertyId && property != UIA_NamePropertyId {
            return Ok(VARIANT::default());
        }
        let info = match ask(self.hwnd, Query::Root(None))? {
            Query::Root(Some(info)) => info,
            _ => return Ok(VARIANT::default()),
        };
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(info.control.id().0),
            _ => VARIANT::from(info.name.as_str()),
        })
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
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider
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

    /// Presses, toggles or chooses the control through its window.
    fn act(&self) -> Result<()> {
        match ask(self.hwnd, Query::Invoke(self.id, false))? {
            Query::Invoke(_, true) => Ok(()),
            _ => Err(not_enabled()),
        }
    }
}

impl IRawElementProviderSimple_Impl for ElementProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<windows::core::IUnknown> {
        let action = self.info()?.action;
        match (pattern, action) {
            (UIA_InvokePatternId, Action::Invoke) => {
                let invoke: IInvokeProvider = self.to_interface();
                Ok(invoke.into())
            }
            (UIA_TogglePatternId, Action::Toggle(_)) => {
                let toggle: IToggleProvider = self.to_interface();
                Ok(toggle.into())
            }
            (UIA_SelectionItemPatternId, Action::Select(_)) => {
                let select: ISelectionItemProvider = self.to_interface();
                Ok(select.into())
            }
            _ => none(),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let e = self.info()?;
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(e.control.id().0),
            UIA_NamePropertyId => VARIANT::from(e.name.as_str()),
            UIA_AutomationIdPropertyId => VARIANT::from(e.automation_id.as_str()),
            UIA_IsEnabledPropertyId => VARIANT::from(e.enabled),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(e.enabled && e.focusable),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(e.focused),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_ToggleToggleStatePropertyId => match e.action {
                Action::Toggle(on) => VARIANT::from(toggle_state(on).0),
                _ => VARIANT::default(),
            },
            UIA_SelectionItemIsSelectedPropertyId => match e.action {
                Action::Select(on) => VARIANT::from(on),
                _ => VARIANT::default(),
            },
            UIA_LiveSettingPropertyId => match e.live {
                Some(Live::Polite) => VARIANT::from(windows::Win32::UI::Accessibility::Polite.0),
                Some(Live::Assertive) => {
                    VARIANT::from(windows::Win32::UI::Accessibility::Assertive.0)
                }
                None => VARIANT::default(),
            },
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
            _ => Err(not_enabled()),
        }
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.root.clone())
    }
}

impl IInvokeProvider_Impl for ElementProvider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act()
    }
}

impl IToggleProvider_Impl for ElementProvider_Impl {
    fn Toggle(&self) -> Result<()> {
        self.act()
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        match self.info()?.action {
            Action::Toggle(on) => Ok(toggle_state(on)),
            _ => Err(not_available()),
        }
    }
}

impl ISelectionItemProvider_Impl for ElementProvider_Impl {
    fn Select(&self) -> Result<()> {
        self.act()
    }

    fn AddToSelection(&self) -> Result<()> {
        // A radio group holds one choice: adding one is choosing it.
        self.act()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        // A radio group cannot be left without a choice.
        Err(not_enabled())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        match self.info()?.action {
            Action::Select(on) => Ok(BOOL::from(on)),
            _ => Ok(BOOL::from(false)),
        }
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.root.cast()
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
