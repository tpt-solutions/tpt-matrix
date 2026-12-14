// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Minimal Objective-C runtime bindings: class lookup, selectors, message sends,
//! and reference counting. Everything is declared by hand; there is no generated code.

use std::ffi::{c_void, CString};

/// An Objective-C object pointer (`id`).
pub type Id = *mut c_void;
/// An Objective-C selector (`SEL`).
pub type Sel = *const c_void;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const std::ffi::c_char) -> Id;
    fn sel_registerName(name: *const std::ffi::c_char) -> Sel;
    fn objc_retain(obj: Id) -> Id;
    fn objc_release(obj: Id);
    // Never called directly: each call site casts it to the exact signature it needs.
    fn objc_msgSend();
}

#[link(name = "Metal", kind = "framework")]
extern "C" {
    fn MTLCreateSystemDefaultDevice() -> Id;
}

/// Returns the system default `MTLDevice`, or null if there is none.
///
/// The result follows the Create rule: the caller owns one reference.
pub fn create_system_default_device() -> Id {
    // SAFETY: the function takes no arguments and returns an object pointer or null.
    unsafe { MTLCreateSystemDefaultDevice() }
}

/// Registers or looks up a selector by name, for example `"UTF8String"`.
///
/// Allocates a temporary C string on each call. That is fine for the scaffold; cache the
/// result if this ever shows up in a profile.
///
/// # Panics
///
/// Panics if `name` contains an interior NUL byte. Selector names are literals, so this
/// cannot happen in practice.
pub fn sel(name: &str) -> Sel {
    let c = CString::new(name).expect("selector names contain no NUL bytes");
    // SAFETY: `c` is a valid NUL-terminated string for the duration of the call.
    unsafe { sel_registerName(c.as_ptr()) }
}

/// Sends a message with no arguments and reads back a result of type `R`.
///
/// `R` must match the Objective-C method's return type exactly, and the method must take
/// no arguments after `self` and `_cmd`. The generic `objc_msgSend` is only correct when
/// the cast signature matches the callee.
///
/// # Safety
///
/// `receiver` must be a valid object (or null, which returns zero), and `selector` must
/// name a zero-argument method whose return type is `R`.
pub unsafe fn send0<R>(receiver: Id, selector: Sel) -> R {
    type Fn0<R> = unsafe extern "C" fn(Id, Sel) -> R;
    // SAFETY: the cast only changes the function-pointer type. `objc_msgSend` is the real
    // entry point, and the caller guarantees the signature matches the method.
    let f: Fn0<R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector) }
}

/// Sends a message with one argument and reads back a result of type `R`.
///
/// # Safety
///
/// `receiver` must be a valid object (or null), and `selector` must name a method taking
/// exactly one argument of type `A` and returning `R`.
pub unsafe fn send1<A, R>(receiver: Id, selector: Sel, a: A) -> R {
    type Fn1<A, R> = unsafe extern "C" fn(Id, Sel, A) -> R;
    // SAFETY: the cast only changes the function-pointer type. The caller guarantees the
    // method signature matches `A` and `R`.
    let f: Fn1<A, R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector, a) }
}

/// Takes an owned reference to an object that is autoreleased or otherwise borrowed.
///
/// Methods such as `commandBuffer` return objects the caller does not own. Retaining them
/// makes the reference outlive the autorelease pool.
///
/// # Safety
///
/// `ptr` must be a valid object pointer, alive at the time of the call.
pub unsafe fn own_borrowed(ptr: Id) -> Object {
    // SAFETY: the caller guarantees `ptr` is a valid object.
    let owned = unsafe { objc_retain(ptr) };
    // SAFETY: `owned` is the reference we just added, so the new `Object` owns exactly one.
    unsafe { Object::from_owned(owned) }
}

/// Sends a message with five arguments and reads back a result of type `R`.
///
/// # Safety
///
/// `receiver` must be a valid object (or null), and `selector` must name a method taking
/// exactly five arguments of types `A` to `E` and returning `R`.
pub unsafe fn send5<A, B, C, D, E, R>(
    receiver: Id,
    selector: Sel,
    a: A,
    b: B,
    c: C,
    d: D,
    e: E,
) -> R {
    type Fn5<A, B, C, D, E, R> = unsafe extern "C" fn(Id, Sel, A, B, C, D, E) -> R;
    // SAFETY: the cast only changes the function-pointer type. The caller guarantees the
    // method signature matches the argument and return types.
    let f: Fn5<A, B, C, D, E, R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector, a, b, c, d, e) }
}

/// Sends a message with four arguments and reads back a result of type `R`.
///
/// # Safety
///
/// `receiver` must be a valid object (or null), and `selector` must name a method taking
/// exactly four arguments of types `A` to `D` and returning `R`.
pub unsafe fn send4<A, B, C, D, R>(receiver: Id, selector: Sel, a: A, b: B, c: C, d: D) -> R {
    type Fn4<A, B, C, D, R> = unsafe extern "C" fn(Id, Sel, A, B, C, D) -> R;
    // SAFETY: the cast only changes the function-pointer type. The caller guarantees the
    // method signature matches the argument and return types.
    let f: Fn4<A, B, C, D, R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector, a, b, c, d) }
}

/// Looks up a class by name, for example `"NSString"`. Returns null if it is not loaded.
pub fn class(name: &str) -> Id {
    let c = CString::new(name).expect("class names contain no NUL bytes");
    // SAFETY: `c` is a valid NUL-terminated string for the duration of the call.
    unsafe { objc_getClass(c.as_ptr()) }
}

/// Sends a message with three arguments and reads back a result of type `R`.
///
/// # Safety
///
/// `receiver` must be a valid object (or null), and `selector` must name a method taking
/// exactly three arguments of types `A`, `B` and `C` and returning `R`.
pub unsafe fn send3<A, B, C, R>(receiver: Id, selector: Sel, a: A, b: B, c: C) -> R {
    type Fn3<A, B, C, R> = unsafe extern "C" fn(Id, Sel, A, B, C) -> R;
    // SAFETY: the cast only changes the function-pointer type. The caller guarantees the
    // method signature matches `A`, `B`, `C` and `R`.
    let f: Fn3<A, B, C, R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector, a, b, c) }
}

/// Sends a message with two arguments and reads back a result of type `R`.
///
/// # Safety
///
/// `receiver` must be a valid object (or null), and `selector` must name a method taking
/// exactly two arguments of types `A` and `B` and returning `R`.
pub unsafe fn send2<A, B, R>(receiver: Id, selector: Sel, a: A, b: B) -> R {
    type Fn2<A, B, R> = unsafe extern "C" fn(Id, Sel, A, B) -> R;
    // SAFETY: the cast only changes the function-pointer type. The caller guarantees the
    // method signature matches `A`, `B` and `R`.
    let f: Fn2<A, B, R> = unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // SAFETY: the caller guarantees `receiver` and `selector` match this call.
    unsafe { f(receiver, selector, a, b) }
}

/// An owned Objective-C reference. Dropping it releases the reference.
pub struct Object {
    ptr: Id,
}

impl Object {
    /// Takes ownership of one reference. `ptr` must be non-null and already retained
    /// (or obtained by the Create rule).
    ///
    /// # Safety
    ///
    /// `ptr` must be a valid object pointer, and the caller must transfer one owned
    /// reference to the returned value.
    pub unsafe fn from_owned(ptr: Id) -> Self {
        Self { ptr }
    }

    /// Returns the raw pointer without transferring ownership.
    pub fn as_ptr(&self) -> Id {
        self.ptr
    }
}

impl Clone for Object {
    fn clone(&self) -> Self {
        // SAFETY: `self.ptr` is a valid object while `self` lives, so retaining it is sound.
        let ptr = unsafe { objc_retain(self.ptr) };
        Self { ptr }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: `self` owns one reference, so releasing it once here is balanced.
        unsafe { objc_release(self.ptr) };
    }
}
