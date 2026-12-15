#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions
"""Generate the Metal compute FFI as pure Rust.

Unlike the Vulkan generator, there is no registry file to read: the Metal headers
ship only with the macOS SDK, which CI for this repo does not need. The method
table below is therefore the source of truth. Each entry names one Objective-C
method the Metal backend calls, with the Rust types of its arguments and return
value. The generator emits one typed wrapper per entry into
crates/tpt-matrix-metal/src/ffi.rs, grouped in a module per Objective-C class or
protocol.

Every wrapper is a thin call through the typed `objc::sendN` helpers in
crates/tpt-matrix-metal/src/objc.rs. The generated file therefore has no hand
written selectors and no hand written message-send casts.

Standard library only. No build.rs. Run it after editing METHODS and commit the
output. CI runs `--check` and fails on any diff.

Usage:
    python tools/ffi-gen/gen_metal.py           # write ffi.rs
    python tools/ffi-gen/gen_metal.py --check   # fail if ffi.rs is stale
"""

import difflib
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "crates" / "tpt-matrix-metal" / "src" / "ffi.rs"

# Rust types allowed in the table, with the reason each one exists.
#   Id              an Objective-C object pointer (`id`)
#   usize           NSUInteger
#   u64             uint64_t (event values)
#   bool            BOOL, passed as a C bool on the targets we support
#   MtlSize         MTLSize, three NSUIntegers, passed by value
#   MtlRegion       MTLRegion, origin plus size, passed by value
#   *const c_void   read-only host memory
#   *mut c_void     writable host memory, or a nil argument
#   *const c_char   a NUL-terminated C string
#   *mut Id         an out-parameter for an NSError
#   ()              no return value
RUST_TYPES = {
    "Id", "usize", "u64", "bool", "MtlSize", "MtlRegion",
    "*const c_void", "*mut c_void", "*const c_char", "*mut Id", "()",
}

# (objc class or protocol, rust module, rust fn, selector, [(arg name, arg type)], return type)
# Factory methods on a class object take the class as `this`, the same as instance methods.
METHODS = [
    # NSObject
    ("NSObject", "ns_object", "new", "new", [], "Id"),

    # NSString
    ("NSString", "ns_string", "string_with_utf8_string",
     "stringWithUTF8String:", [("bytes", "*const c_char")], "Id"),
    ("NSString", "ns_string", "utf8_string", "UTF8String", [], "*const c_char"),

    # MTLDevice
    ("MTLDevice", "device", "name", "name", [], "Id"),
    ("MTLDevice", "device", "new_command_queue", "newCommandQueue", [], "Id"),
    ("MTLDevice", "device", "new_buffer_with_length_options",
     "newBufferWithLength:options:", [("length", "usize"), ("options", "usize")], "Id"),
    ("MTLDevice", "device", "new_texture_with_descriptor",
     "newTextureWithDescriptor:", [("descriptor", "Id")], "Id"),
    ("MTLDevice", "device", "new_sampler_state_with_descriptor",
     "newSamplerStateWithDescriptor:", [("descriptor", "Id")], "Id"),
    ("MTLDevice", "device", "new_library_with_source_options_error",
     "newLibraryWithSource:options:error:",
     [("source", "Id"), ("options", "*mut c_void"), ("error", "*mut Id")], "Id"),
    ("MTLDevice", "device", "new_compute_pipeline_state_with_function_error",
     "newComputePipelineStateWithFunction:error:",
     [("function", "Id"), ("error", "*mut Id")], "Id"),
    ("MTLDevice", "device", "new_shared_event", "newSharedEvent", [], "Id"),

    # MTLLibrary
    ("MTLLibrary", "library", "new_function_with_name",
     "newFunctionWithName:", [("name", "Id")], "Id"),

    # MTLCommandQueue
    ("MTLCommandQueue", "command_queue", "command_buffer", "commandBuffer", [], "Id"),

    # MTLCommandBuffer
    ("MTLCommandBuffer", "command_buffer", "compute_command_encoder",
     "computeCommandEncoder", [], "Id"),
    ("MTLCommandBuffer", "command_buffer", "blit_command_encoder",
     "blitCommandEncoder", [], "Id"),
    ("MTLCommandBuffer", "command_buffer", "commit", "commit", [], "()"),
    ("MTLCommandBuffer", "command_buffer", "wait_until_completed",
     "waitUntilCompleted", [], "()"),
    ("MTLCommandBuffer", "command_buffer", "status", "status", [], "usize"),
    ("MTLCommandBuffer", "command_buffer", "encode_wait_for_event_value",
     "encodeWaitForEvent:value:", [("event", "Id"), ("value", "u64")], "()"),
    ("MTLCommandBuffer", "command_buffer", "encode_signal_event_value",
     "encodeSignalEvent:value:", [("event", "Id"), ("value", "u64")], "()"),

    # MTLCommandEncoder (shared by every encoder kind)
    ("MTLCommandEncoder", "command_encoder", "end_encoding", "endEncoding", [], "()"),

    # MTLComputeCommandEncoder
    ("MTLComputeCommandEncoder", "compute_command_encoder", "set_compute_pipeline_state",
     "setComputePipelineState:", [("pipeline", "Id")], "()"),
    ("MTLComputeCommandEncoder", "compute_command_encoder", "set_buffer_offset_at_index",
     "setBuffer:offset:atIndex:",
     [("buffer", "Id"), ("offset", "usize"), ("index", "usize")], "()"),
    ("MTLComputeCommandEncoder", "compute_command_encoder", "set_texture_at_index",
     "setTexture:atIndex:", [("texture", "Id"), ("index", "usize")], "()"),
    ("MTLComputeCommandEncoder", "compute_command_encoder", "set_sampler_state_at_index",
     "setSamplerState:atIndex:", [("sampler", "Id"), ("index", "usize")], "()"),
    ("MTLComputeCommandEncoder", "compute_command_encoder",
     "dispatch_threadgroups_threads_per_threadgroup",
     "dispatchThreadgroups:threadsPerThreadgroup:",
     [("threadgroups", "MtlSize"), ("threads_per_threadgroup", "MtlSize")], "()"),

    # MTLBlitCommandEncoder
    ("MTLBlitCommandEncoder", "blit_command_encoder",
     "copy_from_buffer_source_offset_to_buffer_destination_offset_size",
     "copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:",
     [("source", "Id"), ("source_offset", "usize"), ("destination", "Id"),
      ("destination_offset", "usize"), ("size", "usize")], "()"),
    ("MTLBlitCommandEncoder", "blit_command_encoder", "synchronize_texture_slice_level",
     "synchronizeTexture:slice:level:",
     [("texture", "Id"), ("slice", "usize"), ("level", "usize")], "()"),

    # MTLBuffer
    ("MTLBuffer", "buffer", "contents", "contents", [], "*mut c_void"),

    # MTLTexture
    ("MTLTexture", "texture", "replace_region_mipmap_level_with_bytes_bytes_per_row",
     "replaceRegion:mipmapLevel:withBytes:bytesPerRow:",
     [("region", "MtlRegion"), ("level", "usize"), ("bytes", "*const c_void"),
      ("bytes_per_row", "usize")], "()"),
    ("MTLTexture", "texture", "get_bytes_bytes_per_row_from_region_mipmap_level",
     "getBytes:bytesPerRow:fromRegion:mipmapLevel:",
     [("bytes", "*mut c_void"), ("bytes_per_row", "usize"), ("region", "MtlRegion"),
      ("level", "usize")], "()"),

    # MTLTextureDescriptor
    ("MTLTextureDescriptor", "texture_descriptor",
     "texture_2d_descriptor_with_pixel_format_width_height_mipmapped",
     "texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
     [("pixel_format", "usize"), ("width", "usize"), ("height", "usize"),
      ("mipmapped", "bool")], "Id"),
    ("MTLTextureDescriptor", "texture_descriptor", "set_usage", "setUsage:",
     [("usage", "usize")], "()"),
    ("MTLTextureDescriptor", "texture_descriptor", "set_storage_mode", "setStorageMode:",
     [("mode", "usize")], "()"),

    # MTLSamplerDescriptor
    ("MTLSamplerDescriptor", "sampler_descriptor", "set_min_filter", "setMinFilter:",
     [("filter", "usize")], "()"),
    ("MTLSamplerDescriptor", "sampler_descriptor", "set_mag_filter", "setMagFilter:",
     [("filter", "usize")], "()"),
    ("MTLSamplerDescriptor", "sampler_descriptor", "set_s_address_mode", "setSAddressMode:",
     [("mode", "usize")], "()"),
    ("MTLSamplerDescriptor", "sampler_descriptor", "set_t_address_mode", "setTAddressMode:",
     [("mode", "usize")], "()"),
    ("MTLSamplerDescriptor", "sampler_descriptor", "set_r_address_mode", "setRAddressMode:",
     [("mode", "usize")], "()"),
]

# Shared struct definitions. The layouts match the Metal headers: three NSUIntegers each.
STRUCTS = '''/// `MTLSize`: three `NSUInteger`s, passed by value to Metal methods.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MtlSize {
    pub width: usize,
    pub height: usize,
    pub depth: usize,
}

impl From<[usize; 3]> for MtlSize {
    fn from(v: [usize; 3]) -> Self {
        Self {
            width: v[0],
            height: v[1],
            depth: v[2],
        }
    }
}

/// `MTLRegion`: an origin and a size, three `NSUInteger`s each.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MtlRegion {
    pub origin: [usize; 3],
    pub size: [usize; 3],
}
'''

HEADER = '''// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

// @generated by tools/ffi-gen/gen_metal.py. Do not edit by hand: change the METHODS
// table in the generator and run it again.

//! Generated Metal FFI: typed wrappers for the Objective-C methods the backend calls.
//!
//! Ownership follows the Cocoa naming rules. A selector that starts with `new` or
//! `copy` returns an owned reference, and the caller must release it (wrap it in an
//! `Object`). Every other selector returns a borrowed reference, and the caller must
//! retain it before it is used after the enclosing autorelease pool drains.
//!
//! Arguments and return values are typed as in the Metal headers. Pointers that the
//! callee only reads are `*const`. Pointers the callee writes are `*mut`.

use std::ffi::{c_char, c_void};

use crate::objc::{self, Id};

'''


def rust_arg(name, ty):
    return f"{name}: {ty}"


def emit_method(entry):
    cls, _module, fn, selector, args, ret = entry
    owned = selector.startswith("new") or selector.startswith("copy") or selector == "new"
    ownership = "Returns an owned reference." if owned else "Returns a borrowed reference."
    params = ["this: Id"] + [rust_arg(n, t) for n, t in args]
    sig_params = ", ".join(params)
    ret_clause = "" if ret == "()" else f" -> {ret}"

    arg_types = [t for _, t in args]
    generic = ", ".join(arg_types + [ret])
    call_args = ", ".join(["this", f"objc::sel(\"{selector}\")"] + [n for n, _ in args])
    helper = f"send{len(args)}"
    lines = []
    lines.append(f"/// `-[{cls} {selector}]`. {ownership}")
    lines.append("///")
    lines.append("/// # Safety")
    lines.append("///")
    lines.append(
        f"/// `this` must be a valid `{cls}` object or a class object, as the method requires."
    )
    if args:
        lines.append("/// The arguments must satisfy the method's own requirements.")
    lines.append(f"pub unsafe fn {fn}({sig_params}){ret_clause} {{")
    lines.append(f"    // SAFETY: the caller guarantees `this` and the arguments match `{selector}`.")
    lines.append(f"    unsafe {{ objc::{helper}::<{generic}>({call_args}) }}")
    lines.append("}")
    return "\n".join(lines)


def generate():
    unknown = {t for *_, args, ret in METHODS for _, t in args} | {r for *_, r in METHODS}
    unknown -= RUST_TYPES
    if unknown:
        raise SystemExit(f"error: unknown Rust types in METHODS: {sorted(unknown)}")
    names = [(e[1], e[2]) for e in METHODS]
    dupes = {n for n in names if names.count(n) > 1}
    if dupes:
        raise SystemExit(f"error: duplicate wrappers: {sorted(dupes)}")
    for entry in METHODS:
        if len(entry[4]) > 5:
            raise SystemExit(
                f"error: {entry[3]} has more than five arguments; add a sendN helper first"
            )

    out = [HEADER, STRUCTS]
    current = None
    for entry in METHODS:
        module = entry[1]
        if module != current:
            if current is not None:
                out.append("}\n")
            out.append(f"/// Methods on `{entry[0]}`.")
            out.append(f"pub mod {module} {{")
            out.append("    use super::*;\n")
            current = module
        out.append(emit_method(entry).replace("\n", "\n    ") )
        out.append("")
    out.append("}")
    return "\n".join(out) + "\n"


def format_rust(text):
    rustfmt = shutil.which("rustfmt")
    if not rustfmt:
        print("warning: rustfmt not found; output is unformatted", file=sys.stderr)
        return text
    result = subprocess.run(
        [rustfmt, "--edition", "2021", "--emit", "stdout"],
        input=text, capture_output=True, text=True, check=True,
    )
    return result.stdout


def main(argv):
    check = "--check" in argv
    text = format_rust(generate())
    if check:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.exists() else ""
        if current != text:
            diff = difflib.unified_diff(
                current.splitlines(), text.splitlines(),
                fromfile=str(OUTPUT), tofile="regenerated", lineterm="",
            )
            sys.stdout.writelines(line + "\n" for line in diff)
            print("error: ffi.rs is stale; run tools/ffi-gen/gen_metal.py", file=sys.stderr)
            return 1
        print(f"ok: {OUTPUT.relative_to(ROOT).as_posix()} is up to date")
        return 0
    with open(OUTPUT, "w", newline="\n", encoding="utf-8") as f:
        f.write(text)
    print(f"wrote {OUTPUT.relative_to(ROOT).as_posix()} ({len(METHODS)} methods)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
