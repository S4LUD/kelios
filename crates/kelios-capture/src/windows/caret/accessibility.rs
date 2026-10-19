//! Focused-control geometry only: no text/value/name reads, tree walks, input,
//! selection changes, accessibility enablement flags or persistent identifiers.
use super::super::*;
use super::caret_worker::FocusKey;
use windows::Win32::{
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, SAFEARRAY,
        },
        Ole::{
            SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize,
            SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype,
        },
        Variant::VT_R8,
    },
    UI::Accessibility::{
        CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
        IUIAutomationTextPattern2, IUIAutomationTextRange, TextPatternRangeEndpoint_End,
        TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPattern2Id, UIA_TextPatternId,
    },
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

pub(super) struct AccessibilityReader {
    client: IUIAutomation2,
    // Fields drop in declaration order: release COM interfaces first.
    _apartment: Apartment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CaretFailure {
    pub stage: &'static str,
    pub hresult: Option<i32>,
}

impl CaretFailure {
    fn missing(stage: &'static str) -> Self {
        Self {
            stage,
            hresult: None,
        }
    }
}

fn step<T>(result: windows::core::Result<T>, stage: &'static str) -> Result<T, CaretFailure> {
    result.map_err(|error| CaretFailure {
        stage,
        hresult: Some(error.code().0),
    })
}

impl AccessibilityReader {
    pub fn new() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = Apartment;
            let client: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            // The defaults are seconds. A slow provider must not build up work;
            // the worker also has one in-flight request and a freshness limit.
            client.SetConnectionTimeout(100).ok()?;
            client.SetTransactionTimeout(100).ok()?;
            Some(Self {
                client,
                _apartment: apartment,
            })
        }
    }

    pub fn position(&self, key: FocusKey) -> Option<(f32, f32)> {
        self.probe(key).ok()
    }

    pub fn probe(&self, key: FocusKey) -> Result<(f32, f32), CaretFailure> {
        unsafe {
            let element = self.focused_element(key)?;
            let range = caret_range(&element)?;
            let point = if let Some(rect) = range_rectangle(&range) {
                rect
            } else {
                // Degenerate insertion ranges commonly have no rectangles.
                // Expand only our local range object, not the user's selection.
                let expanded = step(range.Clone(), "clone-insertion-range")?;
                step(
                    expanded.ExpandToEnclosingUnit(TextUnit_Character),
                    "expand-character-geometry",
                )?;
                let [x, y, _, height] = range_rectangle(&expanded)
                    .ok_or(CaretFailure::missing("no-character-rectangle"))?;
                [x, y, 0.0, height]
            };
            if !key.still_current() {
                return Err(CaretFailure::missing("focus-changed-after-query"));
            }
            rectangle_position(point, key.bounds)
                .ok_or(CaretFailure::missing("invalid-or-outside-capture"))
        }
    }

    fn focused_element(&self, key: FocusKey) -> Result<IUIAutomationElement, CaretFailure> {
        unsafe {
            if !key.still_current() {
                return Err(CaretFailure::missing("focus-changed-before-query"));
            }
            let element = step(self.client.GetFocusedElement(), "focused-element")?;
            if step(element.CurrentProcessId(), "process-property")? as u32 != key.process {
                return Err(CaretFailure::missing("foreign-process"));
            }
            if !step(element.CurrentHasKeyboardFocus(), "keyboard-focus-property")?.as_bool() {
                return Err(CaretFailure::missing("no-keyboard-focus"));
            }
            if step(element.CurrentIsPassword(), "password-property")?.as_bool() {
                return Err(CaretFailure::missing("password-control"));
            }
            if step(element.CurrentIsOffscreen(), "offscreen-property")?.as_bool() {
                return Err(CaretFailure::missing("offscreen-control"));
            }
            Ok(element)
        }
    }

    #[cfg(feature = "caret-diagnostics")]
    pub fn range_details(&self, key: FocusKey) -> Result<String, CaretFailure> {
        unsafe {
            let element = self.focused_element(key)?;
            let control = step(element.CurrentBoundingRectangle(), "control-rectangle")?;
            let text2 = match element
                .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            {
                Ok(pattern) => {
                    let mut active = BOOL(0);
                    match pattern.GetCaretRange(&mut active) {
                        Ok(range) => {
                            format!("active={} {}", active.as_bool(), describe_range(&range))
                        }
                        Err(error) => format!("error={}", error.code().0),
                    }
                }
                Err(error) => format!("unsupported={}", error.code().0),
            };
            let selection =
                match element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    Ok(pattern) => match pattern.GetSelection() {
                        Ok(ranges) => match ranges.Length() {
                            Ok(1) => match ranges.GetElement(0) {
                                Ok(range) => describe_range(&range),
                                Err(error) => format!("range-error={}", error.code().0),
                            },
                            count => format!("count={count:?}"),
                        },
                        Err(error) => format!("selection-error={}", error.code().0),
                    },
                    Err(error) => format!("unsupported={}", error.code().0),
                };
            if !key.still_current() {
                return Err(CaretFailure::missing("focus-changed-during-comparison"));
            }
            Ok(format!(
                "control_rect=[{},{},{},{}] text2=({text2}) selection=({selection})",
                control.left, control.top, control.right, control.bottom
            ))
        }
    }
}

#[cfg(feature = "caret-diagnostics")]
unsafe fn describe_range(range: &IUIAutomationTextRange) -> String {
    unsafe {
        let endpoints = range.CompareEndpoints(
            TextPatternRangeEndpoint_Start,
            range,
            TextPatternRangeEndpoint_End,
        );
        let direct = range_rectangle(range);
        let expanded = range.Clone().ok().and_then(|copy| {
            copy.ExpandToEnclosingUnit(TextUnit_Character).ok()?;
            range_rectangle(&copy)
        });
        format!("endpoints={endpoints:?} direct_rect={direct:?} character_rect={expanded:?}")
    }
}

unsafe fn caret_range(
    element: &IUIAutomationElement,
) -> Result<IUIAutomationTextRange, CaretFailure> {
    // Each unsafe block is scoped to this worker's apartment and borrowed COM
    // objects. No interface is sent across threads.
    unsafe {
        if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        {
            let mut active = BOOL(0);
            if let Ok(range) = pattern.GetCaretRange(&mut active) {
                if !active.as_bool() {
                    return Err(CaretFailure::missing("inactive-text2-caret"));
                }
                return validate_insertion_range(range);
            }
        }
        // Older providers may expose a collapsed selection instead of Text2.
        // Never treat a real selection or whole text box as a caret location.
        let pattern = step(
            element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId),
            "text-pattern-unavailable",
        )?;
        let selections = step(pattern.GetSelection(), "selection-geometry")?;
        if step(selections.Length(), "selection-count")? != 1 {
            return Err(CaretFailure::missing("non-single-selection"));
        }
        validate_insertion_range(step(selections.GetElement(0), "selection-range")?)
    }
}

unsafe fn validate_insertion_range(
    range: IUIAutomationTextRange,
) -> Result<IUIAutomationTextRange, CaretFailure> {
    let difference = unsafe {
        step(
            range.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &range,
                TextPatternRangeEndpoint_End,
            ),
            "compare-insertion-endpoints",
        )?
    };
    validate_collapsed(difference)?;
    Ok(range)
}

fn validate_collapsed(endpoint_difference: i32) -> Result<(), CaretFailure> {
    if endpoint_difference == 0 {
        Ok(())
    } else {
        Err(CaretFailure::missing("not-an-insertion-range"))
    }
}

struct Rectangles(*mut SAFEARRAY);
impl Drop for Rectangles {
    fn drop(&mut self) {
        unsafe {
            let _ = SafeArrayDestroy(self.0);
        }
    }
}

unsafe fn range_rectangle(range: &IUIAutomationTextRange) -> Option<[f64; 4]> {
    unsafe {
        let raw = range.GetBoundingRectangles().ok()?;
        read_rectangle_array(raw)
    }
}

// Takes ownership of the provider's array, including all error paths.
unsafe fn read_rectangle_array(raw: *mut SAFEARRAY) -> Option<[f64; 4]> {
    unsafe {
        if raw.is_null() {
            return None;
        }
        let array = Rectangles(raw);
        if SafeArrayGetDim(array.0) != 1
            || SafeArrayGetElemsize(array.0) != 8
            || SafeArrayGetVartype(array.0).ok()? != VT_R8
        {
            return None;
        }
        let first = SafeArrayGetLBound(array.0, 1).ok()?;
        let last = SafeArrayGetUBound(array.0, 1).ok()?;
        if i64::from(last) - i64::from(first) != 3 {
            return None;
        }
        let mut rect = [0.0f64; 4];
        for (offset, value) in rect.iter_mut().enumerate() {
            let index = first.checked_add(offset as i32)?;
            SafeArrayGetElement(array.0, &index, (value as *mut f64).cast()).ok()?;
        }
        Some(rect)
    }
}

fn rectangle_position([x, y, width, height]: [f64; 4], bounds: CaptureRect) -> Option<(f32, f32)> {
    if ![x, y, width, height].into_iter().all(f64::is_finite) || width < 0.0 || height <= 0.0 {
        return None;
    }
    let (x, y) = (
        x + width / 2.0 - f64::from(bounds.x),
        y + height / 2.0 - f64::from(bounds.y),
    );
    (x >= 0.0 && y >= 0.0 && x < f64::from(bounds.width) && y < f64::from(bounds.height))
        .then_some((x as f32, y as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_provider_control_or_selection_range_must_not_be_mistaken_for_a_caret() {
        assert!(validate_collapsed(0).is_ok());
        for difference in [-100, -1, 1, 100] {
            assert_eq!(
                validate_collapsed(difference).unwrap_err().stage,
                "not-an-insertion-range"
            );
        }
    }
    #[test]
    fn failed_queries_retain_stage_and_hresult_without_control_contents() {
        let code = windows::core::HRESULT(0x80004005u32 as i32);
        let failure = step::<()>(
            Err(windows::core::Error::from_hresult(code)),
            "focused-element",
        )
        .unwrap_err();
        assert_eq!(
            failure,
            CaretFailure {
                stage: "focused-element",
                hresult: Some(code.0)
            }
        );
    }
    #[test]
    fn provider_arrays_are_typed_bounded_and_freed_on_success_and_rejection() {
        use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
        use windows::Win32::System::Variant::VT_I4;
        unsafe {
            assert_eq!(read_rectangle_array(std::ptr::null_mut()), None);
            for count in [0, 3, 5, 8] {
                let array = SafeArrayCreateVector(VT_R8, 0, count);
                assert!(!array.is_null());
                assert_eq!(read_rectangle_array(array), None);
            }
            let wrong = SafeArrayCreateVector(VT_I4, 0, 4);
            assert!(!wrong.is_null());
            assert_eq!(read_rectangle_array(wrong), None);
            let array = SafeArrayCreateVector(VT_R8, -3, 4);
            assert!(!array.is_null());
            for (offset, value) in [-1000.0f64, 200.0, 0.0, 20.0].iter().enumerate() {
                SafeArrayPutElement(array, &(-3 + offset as i32), (value as *const f64).cast())
                    .unwrap();
            }
            assert_eq!(
                read_rectangle_array(array),
                Some([-1000.0, 200.0, 0.0, 20.0])
            );
        }
    }
    #[test]
    fn geometry_accepts_zero_width_and_negative_desktop_coordinates_but_not_invalid_or_other_screens()
     {
        let bounds = CaptureRect {
            x: -1920,
            y: 100,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            rectangle_position([-1000.0, 200.0, 0.0, 20.0], bounds),
            Some((920.0, 110.0))
        );
        for rect in [
            [0.0, 200.0, 0.0, 20.0],
            [-2000.0, 200.0, 1.0, 20.0],
            [-1000.0, 20.0, 1.0, 20.0],
            [-1000.0, 200.0, 1.0, 0.0],
            [-1000.0, 200.0, -1.0, 20.0],
            [f64::NAN, 200.0, 1.0, 20.0],
            [-1000.0, f64::INFINITY, 1.0, 20.0],
        ] {
            assert_eq!(rectangle_position(rect, bounds), None);
        }
    }
}
