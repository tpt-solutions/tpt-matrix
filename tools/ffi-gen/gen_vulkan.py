#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 TPT Solutions
"""Generate the compute-only Vulkan 1.2 FFI subset as pure Rust.

Reads the Khronos Vulkan registry (vk.xml) and writes one deterministic .rs
file. Only the commands listed in COMMANDS are emitted, plus the types, enum
values and API constants they reference, transitively. Standard library only:
no third-party packages, no build.rs. Run it locally and commit the output.

Usage:
    python tools/ffi-gen/gen_vulkan.py <path/to/vk.xml> <output.rs>

The generator refuses to emit anything it does not understand (bitfields,
unknown platform types, non-core commands) so that gaps fail loudly.
"""

import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET

# Recent registries split core commands into BASE (API-agnostic) and
# COMPUTE/GRAPHICS features; accept both spellings for 1.0-1.2.
CORE_FEATURES = (
    "VK_BASE_VERSION_1_0", "VK_COMPUTE_VERSION_1_0", "VK_VERSION_1_0",
    "VK_BASE_VERSION_1_1", "VK_COMPUTE_VERSION_1_1", "VK_VERSION_1_1",
    "VK_BASE_VERSION_1_2", "VK_COMPUTE_VERSION_1_2", "VK_VERSION_1_2",
)

# Commands the compute path uses. Everything they reference is pulled in.
COMMANDS = [
    "vkGetInstanceProcAddr", "vkGetDeviceProcAddr",
    "vkCreateInstance", "vkDestroyInstance", "vkEnumerateInstanceVersion",
    "vkEnumeratePhysicalDevices", "vkGetPhysicalDeviceProperties",
    "vkGetPhysicalDeviceQueueFamilyProperties",
    "vkGetPhysicalDeviceMemoryProperties", "vkGetPhysicalDeviceFormatProperties",
    "vkCreateDevice", "vkDestroyDevice", "vkGetDeviceQueue", "vkDeviceWaitIdle",
    "vkCreateBuffer", "vkDestroyBuffer", "vkGetBufferMemoryRequirements",
    "vkBindBufferMemory", "vkAllocateMemory", "vkFreeMemory",
    "vkMapMemory", "vkUnmapMemory",
    "vkFlushMappedMemoryRanges", "vkInvalidateMappedMemoryRanges",
    "vkCreateImage", "vkDestroyImage", "vkGetImageMemoryRequirements",
    "vkBindImageMemory", "vkCreateImageView", "vkDestroyImageView",
    "vkCreateSampler", "vkDestroySampler",
    "vkCreateShaderModule", "vkDestroyShaderModule",
    "vkCreateDescriptorSetLayout", "vkDestroyDescriptorSetLayout",
    "vkCreatePipelineLayout", "vkDestroyPipelineLayout",
    "vkCreateComputePipelines", "vkDestroyPipeline",
    "vkCreateDescriptorPool", "vkDestroyDescriptorPool", "vkResetDescriptorPool",
    "vkAllocateDescriptorSets", "vkFreeDescriptorSets", "vkUpdateDescriptorSets",
    "vkCreateCommandPool", "vkDestroyCommandPool", "vkResetCommandPool",
    "vkAllocateCommandBuffers", "vkFreeCommandBuffers",
    "vkBeginCommandBuffer", "vkEndCommandBuffer", "vkResetCommandBuffer",
    "vkCmdBindPipeline", "vkCmdBindDescriptorSets", "vkCmdDispatch",
    "vkCmdCopyBuffer", "vkCmdCopyBufferToImage", "vkCmdCopyImageToBuffer",
    "vkCmdPipelineBarrier",
    "vkQueueSubmit", "vkQueueWaitIdle",
    "vkCreateFence", "vkDestroyFence", "vkWaitForFences", "vkResetFences",
    "vkGetFenceStatus",
    "vkCreateSemaphore", "vkDestroySemaphore",
]

# Commands loaded through vkGetInstanceProcAddr with a NULL or instance handle.
GLOBAL_COMMANDS = {"vkGetInstanceProcAddr", "vkCreateInstance",
                   "vkEnumerateInstanceVersion"}
# Exported by the Vulkan loader library itself, not by the core feature lists.
LOADER_EXPORTS = {"vkGetInstanceProcAddr", "vkGetDeviceProcAddr"}
# Device-scoped by first parameter, but loaded from the instance loader.
INSTANCE_LEVEL_OVERRIDE = {"vkGetDeviceProcAddr"}

INSTANCE_HANDLES = {"VkInstance", "VkPhysicalDevice"}
DEVICE_HANDLES = {"VkDevice", "VkQueue", "VkCommandBuffer"}

PRIMITIVES = {
    "char": "c_char", "float": "f32", "double": "f64", "int": "i32",
    "int8_t": "i8", "int16_t": "i16", "int32_t": "i32", "int64_t": "i64",
    "uint8_t": "u8", "uint16_t": "u16", "uint32_t": "u32", "uint64_t": "u64",
    "size_t": "usize", "void": "c_void",
}

# Types whose layout we do not need: pointers to them become opaque.
OPAQUE = {"VkAllocationCallbacks"}

# Function pointer typedefs we hand-map (their parameter lists are not needed).
FUNCPTR_OVERRIDE = {
    "PFN_vkVoidFunction": 'Option<unsafe extern "system" fn()>',
}

# API constants whose Rust type is not usize.
CONST_TYPE_OVERRIDE = {
    "VK_QUEUE_FAMILY_IGNORED": "u32",
    "VK_SUBPASS_EXTERNAL": "u32",
    "VK_REMAINING_MIP_LEVELS": "u32",
    "VK_REMAINING_ARRAY_LAYERS": "u32",
    "VK_WHOLE_SIZE": "u64",
}

# Extra API constants to emit even when not referenced by an array dimension.
EXTRA_CONSTANTS = ["VK_QUEUE_FAMILY_IGNORED", "VK_WHOLE_SIZE",
                   "VK_MAX_PHYSICAL_DEVICE_NAME_SIZE",
                   "VK_UUID_SIZE", "VK_MAX_MEMORY_TYPES",
                   "VK_MAX_MEMORY_HEAPS"]

RUST_KEYWORDS = {"type", "ref", "override", "box", "yield", "final", "move"}


def api_ok(value):
    """True if an XML api="..." attribute (a comma-separated list) includes plain Vulkan."""
    return value is None or "vulkan" in value.split(",")


class GenError(Exception):
    pass


class Registry:
    def __init__(self, root):
        self.root = root
        self.types = {}
        self.enum_blocks = {}   # name -> (kind, [(name, value_text)])
        self.api_constants = {}  # name -> value text
        self.commands = {}
        self.core_commands = set()
        self._index()

    def _index(self):
        for t in self.root.iter("type"):
            name = t.get("name") or t.findtext("name")
            if name is None:
                continue
            if not api_ok(t.get("api")):
                continue
            self.types.setdefault(name, t)

        for block in self.root.iter("enums"):
            name = block.get("name")
            kind = block.get("type")
            values = []
            for e in block.findall("enum"):
                if not api_ok(e.get("api")):
                    continue
                if e.get("alias") is not None:
                    values.append((e.get("name"), "ALIAS:" + e.get("alias")))
                elif e.get("bitpos") is not None:
                    values.append((e.get("name"), str(1 << int(e.get("bitpos")))))
                else:
                    values.append((e.get("name"), e.get("value")))
            if kind in (None, "constants"):
                for n, v in values:
                    self.api_constants[n] = v
            else:
                self.enum_blocks[name] = (kind, values)

        # Only the <commands> section holds definitions; <require> blocks
        # contain same-named reference elements that must not overwrite them.
        for c in self.root.find("commands").findall("command"):
            name = c.get("name") or c.findtext("proto/name")
            if name:
                self.commands[name] = c

        for feature in self.root.iter("feature"):
            if feature.get("name") not in CORE_FEATURES:
                continue
            for req in feature.findall("require"):
                for c in req.findall("command"):
                    self.core_commands.add(c.get("name"))


def parse_int_expr(text):
    t = text.strip()
    if t.startswith("(~0ULL)") or t == "~0ULL":
        return 0xFFFF_FFFF_FFFF_FFFF
    if t.startswith("(~0U)") or t == "~0U":
        return 0xFFFF_FFFF
    return int(t, 0)


def c_type(text):
    """Map a C declaration prefix (e.g. 'const char* const* ') to Rust.

    Returns (rust_type, base_vk_name_or_None).
    """
    stars = text.count("*")
    segs = text.split("*")
    words = [w for w in re.split(r"[\s]+", segs[0]) if w and w != "const"]
    if not words:
        raise GenError("empty base type in %r" % text)
    base = words[-1]
    if base in PRIMITIVES:
        rust = PRIMITIVES[base]
        vk_ref = None
    elif base in OPAQUE:
        rust = "c_void"
        vk_ref = None
    else:
        rust = base
        vk_ref = base
    t = rust
    for i in reversed(range(stars)):
        const = "const" in segs[i].split()
        t = ("*const " if const else "*mut ") + t
    return t, vk_ref


def decl_text(elem):
    """Flatten a declaration element to C text, skipping <comment> children."""
    parts = [elem.text or ""]
    for ch in elem:
        if ch.tag != "comment":
            parts.append("".join(ch.itertext()))
        parts.append(ch.tail or "")
    return "".join(parts)


def c_decl(elem, reg):
    """Return (name, rust_type, base_refs) for a <member> or <param>."""
    full = decl_text(elem)
    name = elem.find("name").text
    idx = full.rfind(name)
    ctype = full[:idx]
    dims_text = full[idx + len(name):]
    if ":" in dims_text:
        raise GenError("bitfield in %s" % name)
    rust, ref = c_type(ctype)
    for dim in reversed(re.findall(r"\[([^\]]+)\]", dims_text)):
        dim = dim.strip()
        if dim.isidentifier():
            reg_const(dim, reg)
        rust = "[%s; %s]" % (rust, dim)
    ident = name if name not in RUST_KEYWORDS else "r#" + name
    return ident, rust, ref


def reg_const(name, reg):
    reg.needed_constants.add(name)


def rust_ident(name):
    return name if name not in RUST_KEYWORDS else "r#" + name


class Generator:
    def __init__(self, reg):
        self.reg = reg
        reg.needed_constants = set(EXTRA_CONSTANTS)
        self.seen = set()
        self.work = []
        self.blocks = {}  # sort key -> code

    def want(self, name):
        if name is None or name in OPAQUE or name in PRIMITIVES:
            return
        if name in FUNCPTR_OVERRIDE:
            return
        if name not in self.seen:
            self.seen.add(name)
            self.work.append(name)

    def emit_enum_consts(self, block_name, alias_type):
        kind, values = self.reg.enum_blocks[block_name]
        out = []
        for n, v in values:
            if v.startswith("ALIAS:"):
                out.append("pub const %s: %s = %s;" % (n, alias_type, v[6:]))
            else:
                out.append("pub const %s: %s = %s;" % (n, alias_type, v))
        return out

    def emit_type(self, name):
        reg = self.reg
        if name in self.reg.enum_blocks and reg.types.get(name) is None:
            kind, _ = reg.enum_blocks[name]
            flags = kind == "bitmask" or name.endswith("FlagBits")
            alias = "u32" if flags else "i32"
            body = ["pub type %s = %s;" % (name, alias)]
            body += self.emit_enum_consts(name, name)
            self.blocks[name] = "\n".join(body)
            return

        t = reg.types.get(name)
        if t is None:
            raise GenError("unknown type %s (not in registry)" % name)
        cat = t.get("category")
        if t.get("alias"):
            self.want(t.get("alias"))
            self.blocks[name] = "pub type %s = %s;" % (name, t.get("alias"))
            return
        if cat == "basetype":
            under = t.find("type")
            if under is None or under.text not in PRIMITIVES:
                raise GenError("unsupported basetype %s" % name)
            self.blocks[name] = "pub type %s = %s;" % (name, PRIMITIVES[under.text])
        elif cat == "enum":
            kind = reg.enum_blocks[name][0] if name in reg.enum_blocks else "enum"
            flags = kind == "bitmask" or name.endswith("FlagBits")
            body = ["pub type %s = %s;" % (name, "u32" if flags else "i32")]
            if name in reg.enum_blocks:
                body += self.emit_enum_consts(name, name)
            self.blocks[name] = "\n".join(body)
        elif cat == "bitmask":
            width = "u64" if "Flags64" in name else "u32"
            self.blocks[name] = "pub type %s = %s;" % (name, width)
            bits = t.get("requires")
            if bits and bits in reg.enum_blocks:
                self.want(bits)  # its constants are emitted once, typed by the bits alias
        elif cat == "handle":
            macro = t.find("type").text
            if macro not in ("VK_DEFINE_HANDLE", "VK_DEFINE_NON_DISPATCHABLE_HANDLE"):
                raise GenError("unknown handle macro %s" % macro)
            self.blocks[name] = (
                "#[repr(transparent)]\n"
                "#[derive(Clone, Copy, PartialEq, Eq, Hash)]\n"
                "pub struct %s(pub u64);" % name
                if macro == "VK_DEFINE_NON_DISPATCHABLE_HANDLE" else
                "#[repr(transparent)]\n"
                "#[derive(Clone, Copy, PartialEq, Eq, Hash)]\n"
                "pub struct %s(pub *mut core::ffi::c_void);" % name)
        elif cat in ("struct", "union"):
            keyword = "struct" if cat == "struct" else "union"
            fields = []
            for m in t.findall("member"):
                if not api_ok(m.get("api")):
                    continue
                ident, rust, ref = c_decl(m, reg)
                self.want(ref)
                fields.append("    pub %s: %s," % (ident, rust))
            body = "#[repr(C)]\n#[derive(Clone, Copy)]\npub %s %s {\n%s\n}" % (
                keyword, name, "\n".join(fields))
            self.blocks[name] = body
        else:
            raise GenError("unsupported category %s for %s" % (cat, name))

    def command_sig(self, cmd_name):
        cmd = self.reg.commands[cmd_name]
        while cmd.get("alias"):  # alias entries carry no prototype
            cmd = self.reg.commands[cmd.get("alias")]
        proto = cmd.find("proto")
        full = decl_text(proto)
        ret_text = full[:full.rfind(proto.find("name").text)].strip()
        if ret_text == "void":
            ret_rust, ret_ref = "()", None
        else:
            ret_rust, ret_ref = c_type(ret_text)
        self.want(ret_ref)
        params = []
        for p in cmd.findall("param"):
            if not api_ok(p.get("api")):
                continue
            ident, rust, ref = c_decl(p, self.reg)
            self.want(ref)
            params.append((ident, rust))
        return params, ret_rust, ret_ref

    def run(self):
        reg = self.reg
        for name in COMMANDS:
            if name not in reg.core_commands and name not in LOADER_EXPORTS:
                raise GenError("%s is not a Vulkan 1.0-1.2 core command" % name)
        pfn = {}
        for name in COMMANDS:
            params, ret, _ = self.command_sig(name)
            args = ", ".join("%s: %s" % (i, r) for i, r in params)
            ret_part = "" if ret == "()" else " -> " + ret
            pfn[name] = 'pub type PFN_%s = unsafe extern "system" fn(%s)%s;' % (
                name, args, ret_part)
        for name in FUNCPTR_OVERRIDE:
            self.blocks[name] = "pub type %s = %s;" % (name, FUNCPTR_OVERRIDE[name])
        while self.work:
            self.emit_type(self.work.pop())
        # Resolve API constants referenced by array dimensions.
        const_lines = []
        for cname in sorted(reg.needed_constants):
            if cname not in reg.api_constants:
                raise GenError("missing API constant %s" % cname)
            ty = CONST_TYPE_OVERRIDE.get(cname, "usize")
            value = reg.api_constants[cname]
            if value.startswith("ALIAS:"):
                value = reg.api_constants[value[6:]]
            const_lines.append("pub const %s: %s = %s;" % (
                cname, ty, parse_int_expr(value) if "~" in value else value))
        types = [self.blocks[k] for k in sorted(self.blocks)]
        return const_lines, types, pfn


def group_of(name, cmd_params):
    if name in GLOBAL_COMMANDS:
        return "global"
    if name in INSTANCE_LEVEL_OVERRIDE:
        return "instance"
    first = cmd_params[0][1] if cmd_params else None
    if first is None:
        return "global"
    base = first.replace("*const ", "").replace("*mut ", "")
    if base in INSTANCE_HANDLES:
        return "instance"
    if base in DEVICE_HANDLES:
        return "device"
    raise GenError("cannot classify %s" % name)


def emit_loaders(gen):
    groups = {"global": [], "instance": [], "device": []}
    for name in COMMANDS:
        if name == "vkGetInstanceProcAddr":
            continue  # exported by the Vulkan loader library itself
        params, _, _ = gen.command_sig(name)
        groups[group_of(name, params)].append(name)

    out = []
    out.append(
        "macro_rules! load_fn {\n"
        "    ($get:expr, $handle:expr, $name:literal, $ty:ty) => {{\n"
        "        match $get($handle, concat!($name, \"\\0\").as_ptr() as *const c_char) {\n"
        "            Some(f) => Ok(core::mem::transmute::<\n"
        "                unsafe extern \"system\" fn(),\n"
        "                $ty,\n"
        "            >(f)),\n"
        "            None => Err($name),\n"
        "        }\n"
        "    }};\n"
        "}\n")

    spec = [
        ("GlobalCommands", "global", "PFN_vkGetInstanceProcAddr",
         "get: PFN_vkGetInstanceProcAddr", "VkInstance(core::ptr::null_mut())"),
        ("InstanceCommands", "instance", "PFN_vkGetInstanceProcAddr",
         "get: PFN_vkGetInstanceProcAddr, instance: VkInstance", "instance"),
        ("DeviceCommands", "device", "PFN_vkGetDeviceProcAddr",
         "get: PFN_vkGetDeviceProcAddr, device: VkDevice", "device"),
    ]
    for struct, group, _, args, handle in spec:
        fields = []
        loads = []
        for name in groups[group]:
            fields.append("    pub %s: PFN_%s," % (name, name))
            loads.append("            %s: load_fn!(get, %s, \"%s\", PFN_%s)?," % (
                name, handle, name, name))
        out.append(
            "/// Function pointers loaded at the %s level.\n"
            "#[derive(Clone, Copy)]\npub struct %s {\n%s\n}\n" % (
                group, struct, "\n".join(fields)))
        out.append(
            "impl %s {\n"
            "    /// Loads every command in this table.\n"
            "    ///\n"
            "    /// # Safety\n"
            "    /// The loader must be valid for the handle it is given and the\n"
            "    /// handle must outlive the returned table.\n"
            "    pub unsafe fn load(%s) -> Result<Self, &'static str> {\n"
            "        unsafe {\n            Ok(Self {\n%s\n            })\n        }\n    }\n}\n" % (
                struct, args, "\n".join(loads)))
    return out


def main(argv):
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    tree = ET.parse(argv[1])
    reg = Registry(tree.getroot())
    gen = Generator(reg)
    const_lines, types, pfn = gen.run()
    with open(argv[1], encoding="utf-8") as f:
        m = re.search(r"VK_HEADER_VERSION</name> (\d+)", f.read())
    header_version = m.group(1) if m else "unknown"
    lines = [
        "// SPDX-License-Identifier: MIT OR Apache-2.0",
        "// Copyright (c) 2026 TPT Solutions",
        "//",
        "// @generated by tools/ffi-gen/gen_vulkan.py from vk.xml "
        "(VK_HEADER_VERSION %s). Do not edit by hand." % header_version,
        "// Regenerate with: python tools/ffi-gen/gen_vulkan.py <vk.xml> "
        "crates/tpt-matrix-core/src/vulkan/sys.rs",
        "",
        "#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code, missing_docs)]",
        "",
        "use core::ffi::{c_char, c_void};",
        "",
        "// ---- API constants ----",
    ]
    lines += const_lines
    lines += ["", "// ---- Types ----"]
    lines += types
    lines += ["", "// ---- Function pointer types ----"]
    lines += [pfn[name] for name in COMMANDS]
    lines += ["", "// ---- Loaders ----"]
    lines += emit_loaders(gen)
    with open(argv[2], "w", newline="\n", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    # Format with the pinned rustfmt so regeneration is byte-for-byte stable.
    rustfmt = shutil.which("rustfmt")
    if rustfmt:
        subprocess.run([rustfmt, "--edition", "2021", argv[2]], check=True)
    else:
        print("warning: rustfmt not found; output is unformatted", file=sys.stderr)
    print("wrote %s: %d constants, %d types, %d commands" % (
        argv[2], len(const_lines), len(types), len(COMMANDS)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
