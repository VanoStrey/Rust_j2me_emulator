use crate::bridge::context::{GraphicsTarget, VmContext};
use crate::nokia::direct_graphics::DirectGraphics;
use j2me_core::heap::object::{ArrayData, Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::threads::scheduler::Scheduler;
use j2me_core::vm::class_loader::ClassLoader;

#[derive(Debug, PartialEq, Eq)]
pub enum ArrayCopyError {
    NullPointer,
    IndexOutOfBounds,
    ArrayStore,
}

/// Deterministic Unix epoch base (2006-01-01T00:00:00Z in ms) added to Java wall-clock
/// APIs (`System.currentTimeMillis()`, `Date`, `Calendar`) so games initializing
/// `long lastTime = 0` and checking `System.currentTimeMillis() - lastTime >= 3000`
/// on boot see a realistic positive epoch timestamp while `scheduler.current_time_ms`
/// remains a zero-based monotonic tick clock.
pub const J2ME_EPOCH_BASE_MS: u64 = 1_136_073_600_000;

/// Maps the virtual scheduler clock to Java wall-clock milliseconds.
/// Values that already look like an absolute epoch timestamp are passed through.
#[inline]
pub fn wall_clock_ms(virtual_ms: u64) -> u64 {
    if virtual_ms >= J2ME_EPOCH_BASE_MS {
        virtual_ms
    } else {
        J2ME_EPOCH_BASE_MS.saturating_add(virtual_ms)
    }
}

#[inline]
pub(in crate::bridge) fn graphics_target_name(target: GraphicsTarget) -> &'static str {
    match target {
        GraphicsTarget::Display => "Display",
        GraphicsTarget::GameCanvas(_) => "GameCanvas",
        GraphicsTarget::Image(_) => "Image",
    }
}

#[inline]
pub(in crate::bridge) fn is_builtin_interface(cls: &str) -> bool {
    matches!(
        cls,
        "java/lang/Runnable"
            | "java/util/Enumeration"
            | "java/io/DataInput"
            | "java/io/DataOutput"
            | "javax/microedition/lcdui/CommandListener"
            | "javax/microedition/lcdui/ItemStateListener"
            | "javax/microedition/lcdui/ItemCommandListener"
            | "com/nokia/mid/ui/DirectGraphics"
            | "javax/microedition/media/Player"
            | "javax/microedition/media/Control"
            | "javax/microedition/media/PlayerListener"
            | "javax/microedition/media/control/VolumeControl"
            | "javax/microedition/media/control/ToneControl"
            | "javax/microedition/rms/RecordEnumeration"
            | "javax/microedition/rms/RecordFilter"
            | "javax/microedition/rms/RecordComparator"
            | "javax/microedition/rms/RecordListener"
            | "javax/microedition/io/Connection"
            | "javax/microedition/io/InputConnection"
            | "javax/microedition/io/OutputConnection"
            | "javax/microedition/io/StreamConnection"
            | "javax/microedition/io/ContentConnection"
            | "javax/microedition/io/HttpConnection"
            | "javax/microedition/io/SocketConnection"
    )
}

#[inline]
pub(crate) fn with_graphics_target_mut<F>(context: &mut VmContext, target: GraphicsTarget, f: F)
where
    F: FnOnce(&mut [u32]),
{
    match target {
        GraphicsTarget::Display => {
            f(&mut context.framebuffer);
            context.screen_dirty = true;
        }
        GraphicsTarget::Image(t_id) => {
            if let Some(img) = context.images.get_mut(&t_id) {
                f(&mut img.pixels);
            }
        }
        GraphicsTarget::GameCanvas(c_id) => {
            if let Some(buf) = context.game_canvas_buffers.get_mut(&c_id) {
                f(buf);
            }
        }
    }
}

#[inline]
pub(crate) fn with_graphics_target_ref<F, R>(
    context: &VmContext,
    target: GraphicsTarget,
    f: F,
) -> Option<R>
where
    F: FnOnce(&[u32]) -> R,
{
    match target {
        GraphicsTarget::Display => Some(f(&context.framebuffer)),
        GraphicsTarget::Image(t_id) => context.images.get(&t_id).map(|img| f(&img.pixels)),
        GraphicsTarget::GameCanvas(c_id) => {
            context.game_canvas_buffers.get(&c_id).map(|buf| f(buf))
        }
    }
}

pub struct NativeBridge;

impl NativeBridge {
    pub fn object_to_java_string(heap: &Heap, oid: ObjectId) -> String {
        if let Some(s) = heap.get_string_utf8(oid) {
            s
        } else if let Some(ObjectData::Instance(inst)) = heap.get(oid) {
            if inst.class_name == "java/lang/StringBuffer"
                || inst.class_name == "java/lang/StringBuilder"
            {
                let sid = heap.get_field(oid, "str").as_object().ok().flatten();
                sid.and_then(|id| heap.get_string_utf8(id))
                    .unwrap_or_default()
            } else if inst.class_name == "java/io/ByteArrayOutputStream" {
                let buf_id = heap.get_field(oid, "buf").as_object().ok().flatten();
                let raw: Vec<u8> = buf_id
                    .and_then(|id| heap.get(id))
                    .and_then(|o| match o {
                        ObjectData::Array(ArrayData::Byte(b)) => {
                            Some(b.iter().map(|&x| x as u8).collect())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                Self::decode_string_bytes(&raw, None)
            } else if inst.class_name == "java/lang/Integer" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Long" {
                heap.get_field(oid, "value")
                    .as_long()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Boolean" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| if v != 0 { "true" } else { "false" })
                    .unwrap_or("false")
                    .to_string()
            } else if inst.class_name == "java/lang/Byte" || inst.class_name == "java/lang/Short" {
                heap.get_field(oid, "value")
                    .as_int()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Character" {
                heap.get_field(oid, "value")
                    .as_int()
                    .ok()
                    .and_then(|v| char::from_u32(v as u32))
                    .map(|c| c.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Float" {
                heap.get_field(oid, "value")
                    .as_float()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Double" {
                heap.get_field(oid, "value")
                    .as_double()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            } else if inst.class_name == "java/lang/Class" {
                let name = heap
                    .get_field(oid, "name")
                    .as_object()
                    .ok()
                    .flatten()
                    .and_then(|id| heap.get_string_utf8(id))
                    .unwrap_or_else(|| "java.lang.Class".to_string());
                format!("class {}", name.replace('/', "."))
            } else {
                format!("{}@{:x}", inst.class_name.replace('/', "."), oid.0)
            }
        } else if let Some(ObjectData::Array(arr)) = heap.get(oid) {
            match arr {
                ArrayData::Boolean(_) => format!("[Z@{:x}", oid.0),
                ArrayData::Byte(_) => format!("[B@{:x}", oid.0),
                ArrayData::Char(_) => format!("[C@{:x}", oid.0),
                ArrayData::Short(_) => format!("[S@{:x}", oid.0),
                ArrayData::Int(_) => format!("[I@{:x}", oid.0),
                ArrayData::Long(_) => format!("[J@{:x}", oid.0),
                ArrayData::Float(_) => format!("[F@{:x}", oid.0),
                ArrayData::Double(_) => format!("[D@{:x}", oid.0),
                ArrayData::Reference(elements) => {
                    let elem_cls = elements
                        .iter()
                        .filter_map(|opt| *opt)
                        .find_map(|id| match heap.get(id) {
                            Some(ObjectData::Instance(i)) => Some(i.class_name.clone()),
                            Some(ObjectData::String(_)) => Some("java/lang/String".to_string()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "java/lang/Object".to_string());
                    format!("[L{};@{:x}", elem_cls.replace('/', "."), oid.0)
                }
            }
        } else {
            format!("Object@{:x}", oid.0)
        }
    }

    pub fn normalize_jar_resource_path(path: &str) -> String {
        let mut segments = Vec::new();
        for seg in path.split('/') {
            if seg.is_empty() || seg == "." {
                continue;
            } else if seg == ".." {
                segments.pop();
            } else {
                segments.push(seg);
            }
        }
        segments.join("/")
    }

    pub fn validate_direct_graphics_bounds(
        offset: i32,
        scanlength: i32,
        width: i32,
        height: i32,
        arr_len: usize,
    ) -> bool {
        if offset < 0 {
            return false;
        }
        if width > 0 && height > 0 {
            let h_sub_1 = (height as i64) - 1;
            let w_sub_1 = (width as i64) - 1;
            let scan64 = scanlength as i64;
            let off64 = offset as i64;
            let stride_prod = match h_sub_1.checked_mul(scan64) {
                Some(p) => p,
                None => return false,
            };
            let last_start = match off64.checked_add(stride_prod) {
                Some(s) => s,
                None => return false,
            };
            let min_idx = off64.min(last_start);
            let max_start = off64.max(last_start);
            let max_idx = match max_start.checked_add(w_sub_1) {
                Some(m) => m,
                None => return false,
            };
            if min_idx < 0 || max_idx >= (arr_len as i64) {
                return false;
            }
        }
        true
    }

    pub fn validate_direct_graphics_byte_bounds(
        offset: i32,
        scanlength: i32,
        width: i32,
        height: i32,
        arr_len: usize,
        format: i32,
    ) -> bool {
        if offset < 0 {
            return false;
        }
        if width <= 0 || height <= 0 {
            return true;
        }
        if Self::validate_direct_graphics_bounds(offset, scanlength, width, height, arr_len) {
            return true;
        }
        let off = offset as usize;
        let w = width as usize;
        let h = height as usize;
        let scan = scanlength.max(0) as usize;
        match format {
            DirectGraphics::TYPE_BYTE_1_GRAY => {
                let bytes_needed_pixels = off + ((h - 1) * scan + w).div_ceil(8);
                let bytes_needed_bytes = off + (h - 1) * scan + w.div_ceil(8);
                bytes_needed_pixels <= arr_len || bytes_needed_bytes <= arr_len
            }
            DirectGraphics::TYPE_BYTE_1_GRAY_VERTICAL => {
                let bytes_needed = off + (h.div_ceil(8) - 1) * scan + w;
                bytes_needed <= arr_len
            }
            DirectGraphics::TYPE_BYTE_2_GRAY => {
                let bytes_needed = off + ((h - 1) * scan + w).div_ceil(4);
                bytes_needed <= arr_len
            }
            DirectGraphics::TYPE_BYTE_4_GRAY => {
                let bytes_needed = off + ((h - 1) * scan + w).div_ceil(2);
                bytes_needed <= arr_len
            }
            _ => false,
        }
    }

    /// Zero-allocation fast path for hot native calls inside `step_slice_with_native`.
    /// Returns `None` to fall back cleanly to `StepResult::NativeCall` for rare/scheduler/error paths.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_inline(
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
        current_time_ms: u64,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if class_name.contains('.') {
            return None;
        }
        if class_name.contains('.') {
            return None;
        }
        if let Some(res) = Self::dispatch_inline_lang(
            class_name,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            context,
            current_time_ms,
        ) {
            return Some(res);
        }
        if let Some(res) =
            Self::dispatch_inline_io(class_name, method_name, receiver, args, heap)
        {
            return Some(res);
        }
        if let Some(res) =
            Self::dispatch_inline_media(class_name, method_name, receiver, args, context)
        {
            return Some(res);
        }
        Self::dispatch_inline_lcdui(
            class_name,
            method_name,
            descriptor,
            receiver,
            args,
            heap,
            class_loader,
            context,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<Option<JavaValue>, String> {
        if class_name == "java/lang/Object" && method_name == "<init>" {
            return Ok(None);
        }
        let cls = j2me_core::vm::class_loader::normalize_class_name(class_name);
        let cls_s = cls.as_ref();
        let is_app_class = class_loader.classes.contains_key(cls_s);
        macro_rules! try_mod {
            ($call:expr) => {
                if let Some(res) = $call {
                    return res;
                }
            };
        }
        if matches!(
            method_name,
            "getClass" | "wait" | "notify" | "notifyAll"
        ) || (is_app_class && matches!(method_name, "hashCode" | "equals" | "toString"))
        {
            try_mod!(Self::dispatch_cldc_core(
                &cls,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx
            ));
        }

        if !is_app_class {
            if cls_s.ends_with("Exception") || cls_s.ends_with("Error") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
            if cls_s.starts_with("java/lang/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("java/util/") || cls_s.starts_with("java/security/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("java/io/") {
                if cls_s == "java/io/PrintStream" {
                    try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                }
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s == "javax/microedition/lcdui/Graphics" {
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if cls_s == "javax/microedition/lcdui/Image" || cls_s == "javax/microedition/lcdui/Font" {
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/lcdui/game/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if cls_s.starts_with("javax/microedition/lcdui/") || cls_s.starts_with("javax/microedition/midlet/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/m3g/") {
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("com/mascotcapsule/") {
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/rms/") {
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/media/") {
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if cls_s.starts_with("javax/microedition/io/") || cls_s.starts_with("javax/bluetooth/") || cls_s.starts_with("javax/wireless/") {
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
        } else if let Some(base) = class_loader.nearest_builtin_super(&cls) {
            if matches!(
                base.as_str(),
                "javax/microedition/lcdui/game/Sprite"
                    | "javax/microedition/lcdui/game/TiledLayer"
                    | "javax/microedition/lcdui/game/Layer"
                    | "javax/microedition/lcdui/game/LayerManager"
            ) {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if base == "javax/microedition/lcdui/game/GameCanvas" {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            } else if base.starts_with("javax/microedition/lcdui/")
                || base.starts_with("javax/microedition/midlet/")
                || base.starts_with("com/nokia/mid/ui/")
            {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/io/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/util/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else if base.starts_with("java/lang/") {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            } else {
                try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
                try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
                try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            }
        } else if class_loader.has_builtin_non_object_super(&cls)
            || cls.ends_with("Enumerator")
            || cls.ends_with("InputStream")
            || cls.ends_with("/Timer")
        {
            try_mod!(Self::dispatch_cldc_core(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_io(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_cldc_lang(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_cldc_util(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_lcdui(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_lcdui_graphics(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, context));
            try_mod!(Self::dispatch_vendor_media(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_rms_io_extra(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_m3g(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
            try_mod!(Self::dispatch_mascot(&cls, class_name, method_name, descriptor, receiver, args, heap, class_loader, scheduler, context, thread_idx));
        }

        // Targeted fallbacks for remaining JSR-179 & M3G Image.getReferences callers
        if cls == "javax/microedition/location/LocationProvider"
            && matches!(method_name, "getInstance" | "getLastKnownLocation")
        {
            return Ok(Some(JavaValue::NULL));
        }
        if cls == "javax/microedition/lcdui/Image"
            && method_name == "getReferences"
            && descriptor.contains("m3g/Object3D")
        {
            return Ok(Some(JavaValue::Int(0)));
        }

        // Universal java.lang.Object fallback for built-in classes that didn't override equals/hashCode/toString
        if (method_name == "equals" && descriptor == "(Ljava/lang/Object;)Z")
            || (method_name == "hashCode" && descriptor == "()I")
            || (method_name == "toString" && descriptor == "()Ljava/lang/String;")
        {
            try_mod!(Self::dispatch_cldc_core(
                &cls,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                scheduler,
                context,
                thread_idx
            ));
        }

        // Generic M3G & MascotCapsule fallback: strictly respect return_desc for primitives and objects
        if cls.contains("micro3d") || cls.contains("m3g") {
            let sig = format!("{}.{}{}", cls, method_name, descriptor);
            context.unhandled_natives.insert(sig.clone());
            context.unhandled_native_calls += 1;
            if let Some(wb) = context.whitebox.as_mut() {
                wb.record_unhandled_api(context.tick_count, sig);
            }
            let return_desc = if let Some(idx) = descriptor.rfind(')') {
                &descriptor[idx + 1..]
            } else {
                descriptor
            };
            if return_desc == "V" {
                return Ok(None);
            }
            if return_desc == "Z" {
                return Ok(Some(JavaValue::Int(if context.strict_mode { 0 } else { 1 })));
            }
            if return_desc == "F" {
                return Ok(Some(JavaValue::Float(0.0)));
            }
            if return_desc == "D" {
                return Ok(Some(JavaValue::Double(0.0)));
            }
            if return_desc == "J" {
                return Ok(Some(JavaValue::Long(0)));
            }
            if return_desc == "I" || return_desc == "S" || return_desc == "B" || return_desc == "C"
            {
                return Ok(Some(JavaValue::Int(0)));
            }
            if return_desc.starts_with('L') && return_desc.ends_with(';') {
                if context.strict_mode {
                    return Ok(Some(JavaValue::Object(None)));
                }
                let target_cls = &return_desc[1..return_desc.len() - 1];
                let stub_id = heap.alloc_instance(target_cls);
                return Ok(Some(JavaValue::Object(Some(stub_id))));
            }
        }

        // Universal Stub Fallback (Siemens / Motorola / Nokia / MIDP 2.1 / Vendor extensions)
        let sig = format!("{}.{}{}", cls, method_name, descriptor);
        context.unhandled_natives.insert(sig.clone());
        context.unhandled_native_calls += 1;
        if let Some(wb) = context.whitebox.as_mut() {
            wb.record_unhandled_api(context.tick_count, sig);
        }
        if std::env::var_os("J2ME_DEBUG_NATIVE").is_some() {
            println!(
                "[UNHANDLED NATIVE] {}.{}{} -> universal stub fallback",
                cls, method_name, descriptor
            );
        }
        let return_desc = if let Some(idx) = descriptor.rfind(')') {
            &descriptor[idx + 1..]
        } else {
            descriptor
        };

        if return_desc == "V" || method_name == "<init>" {
            return Ok(None);
        }
        if return_desc == "Z" {
            let val = if !context.strict_mode
                && (method_name.starts_with("isSupported")
                    || method_name.starts_with("isAvailable")
                    || method_name.starts_with("can")
                    || method_name.starts_with("has"))
            {
                1
            } else {
                0
            };
            return Ok(Some(JavaValue::Int(val)));
        }
        if return_desc == "I" || return_desc == "S" || return_desc == "B" || return_desc == "C" {
            return Ok(Some(JavaValue::Int(0)));
        }
        if return_desc == "J" {
            return Ok(Some(JavaValue::Long(0)));
        }
        if return_desc == "F" {
            return Ok(Some(JavaValue::Float(0.0)));
        }
        if return_desc == "D" {
            return Ok(Some(JavaValue::Double(0.0)));
        }
        if return_desc.starts_with('[') {
            let arr_id = match return_desc {
                "[Z" => heap.alloc_array(ArrayData::Boolean(Vec::new())),
                "[B" => heap.alloc_array(ArrayData::Byte(Vec::new())),
                "[C" => heap.alloc_array(ArrayData::Char(Vec::new())),
                "[S" => heap.alloc_array(ArrayData::Short(Vec::new())),
                "[I" => heap.alloc_array(ArrayData::Int(Vec::new())),
                "[J" => heap.alloc_array(ArrayData::Long(Vec::new())),
                "[F" => heap.alloc_array(ArrayData::Float(Vec::new())),
                "[D" => heap.alloc_array(ArrayData::Double(Vec::new())),
                _ => heap.alloc_array(ArrayData::Reference(Vec::new())),
            };
            return Ok(Some(JavaValue::Object(Some(arr_id))));
        }
        if return_desc.starts_with('L') && return_desc.ends_with(';') {
            if !context.strict_mode
                && (method_name.starts_with("get")
                    || method_name.starts_with("create")
                    || method_name == "instance")
            {
                let target_cls = &return_desc[1..return_desc.len() - 1];
                let stub_id = heap.alloc_instance(target_cls);
                return Ok(Some(JavaValue::Object(Some(stub_id))));
            }
            return Ok(Some(JavaValue::Object(None)));
        }

        Ok(Some(JavaValue::default_for_descriptor(return_desc)))
    }

    pub(in crate::bridge) fn handle_arraycopy(args: &[JavaValue], heap: &mut Heap) -> Result<(), ArrayCopyError> {
        if args.len() < 5 {
            return Err(ArrayCopyError::ArrayStore);
        }
        let src_id = match args[0]
            .as_object()
            .map_err(|_| ArrayCopyError::ArrayStore)?
        {
            Some(id) => id,
            None => return Err(ArrayCopyError::NullPointer),
        };
        let src_pos_raw = args[1].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;
        let dst_id = match args[2]
            .as_object()
            .map_err(|_| ArrayCopyError::ArrayStore)?
        {
            Some(id) => id,
            None => return Err(ArrayCopyError::NullPointer),
        };
        let dst_pos_raw = args[3].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;
        let len_raw = args[4].as_int().map_err(|_| ArrayCopyError::ArrayStore)?;

        if src_pos_raw < 0 || dst_pos_raw < 0 || len_raw < 0 {
            return Err(ArrayCopyError::IndexOutOfBounds);
        }

        let src_pos = src_pos_raw as usize;
        let dst_pos = dst_pos_raw as usize;
        let len = len_raw as usize;

        let src_data = match heap.get(src_id) {
            Some(ObjectData::Array(arr)) => arr.clone(),
            _ => return Err(ArrayCopyError::ArrayStore),
        };

        let dst_obj = heap.get_mut(dst_id).ok_or(ArrayCopyError::NullPointer)?;
        let dst_arr = dst_obj.as_array_mut().ok_or(ArrayCopyError::ArrayStore)?;

        let src_len = match &src_data {
            ArrayData::Byte(s) => s.len(),
            ArrayData::Int(s) => s.len(),
            ArrayData::Short(s) => s.len(),
            ArrayData::Char(s) => s.len(),
            ArrayData::Boolean(s) => s.len(),
            ArrayData::Long(s) => s.len(),
            ArrayData::Float(s) => s.len(),
            ArrayData::Double(s) => s.len(),
            ArrayData::Reference(s) => s.len(),
        };

        let dst_len = match &dst_arr {
            ArrayData::Byte(d) => d.len(),
            ArrayData::Int(d) => d.len(),
            ArrayData::Short(d) => d.len(),
            ArrayData::Char(d) => d.len(),
            ArrayData::Boolean(d) => d.len(),
            ArrayData::Long(d) => d.len(),
            ArrayData::Float(d) => d.len(),
            ArrayData::Double(d) => d.len(),
            ArrayData::Reference(d) => d.len(),
        };

        if src_pos.saturating_add(len) > src_len || dst_pos.saturating_add(len) > dst_len {
            return Err(ArrayCopyError::IndexOutOfBounds);
        }

        if len == 0 {
            let types_match = matches!(
                (&src_data, &dst_arr),
                (ArrayData::Byte(_), ArrayData::Byte(_))
                    | (ArrayData::Int(_), ArrayData::Int(_))
                    | (ArrayData::Short(_), ArrayData::Short(_))
                    | (ArrayData::Char(_), ArrayData::Char(_))
                    | (ArrayData::Boolean(_), ArrayData::Boolean(_))
                    | (ArrayData::Long(_), ArrayData::Long(_))
                    | (ArrayData::Float(_), ArrayData::Float(_))
                    | (ArrayData::Double(_), ArrayData::Double(_))
                    | (ArrayData::Reference(_), ArrayData::Reference(_))
            );
            if !types_match {
                return Err(ArrayCopyError::ArrayStore);
            }
            return Ok(());
        }

        match (src_data, dst_arr) {
            (ArrayData::Byte(s), ArrayData::Byte(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Int(s), ArrayData::Int(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Short(s), ArrayData::Short(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Char(s), ArrayData::Char(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Boolean(s), ArrayData::Boolean(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Long(s), ArrayData::Long(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Float(s), ArrayData::Float(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Double(s), ArrayData::Double(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            (ArrayData::Reference(s), ArrayData::Reference(d)) => {
                d[dst_pos..dst_pos + len].copy_from_slice(&s[src_pos..src_pos + len]);
            }
            _ => return Err(ArrayCopyError::ArrayStore),
        }

        Ok(())
    }

    pub fn java_objects_equal(heap: &Heap, a: Option<ObjectId>, b: Option<ObjectId>) -> bool {
        if a == b {
            return true;
        }
        match (a, b) {
            (Some(id_a), Some(id_b)) => {
                let str_a = heap.get_string_utf8(id_a);
                let str_b = heap.get_string_utf8(id_b);
                if str_a.is_some() || str_b.is_some() {
                    return str_a.is_some() && str_a == str_b;
                }

                let cls_a = heap
                    .get(id_a)
                    .and_then(|o| o.as_instance())
                    .map(|i| i.class_name.clone());
                let cls_b = heap
                    .get(id_b)
                    .and_then(|o| o.as_instance())
                    .map(|i| i.class_name.clone());
                match (cls_a, cls_b) {
                    (Some(ca), Some(cb)) if ca == cb => {
                        if matches!(
                            ca.as_str(),
                            "java/lang/Integer"
                                | "java/lang/Byte"
                                | "java/lang/Short"
                                | "java/lang/Character"
                                | "java/lang/Boolean"
                        ) {
                            let va = heap.get_field(id_a, "value").as_int().ok();
                            let vb = heap.get_field(id_b, "value").as_int().ok();
                            va.is_some() && va == vb
                        } else if ca == "java/lang/Long" {
                            let va = heap.get_field(id_a, "value").as_long().ok();
                            let vb = heap.get_field(id_b, "value").as_long().ok();
                            va.is_some() && va == vb
                        } else if ca == "java/lang/Double" {
                            let va = heap.get_field(id_a, "value").as_double().ok();
                            let vb = heap.get_field(id_b, "value").as_double().ok();
                            va.is_some() && va.map(|v| v.to_bits()) == vb.map(|v| v.to_bits())
                        } else if ca == "java/lang/Float" {
                            let va = heap.get_field(id_a, "value").as_float().ok();
                            let vb = heap.get_field(id_b, "value").as_float().ok();
                            va.is_some() && va.map(|v| v.to_bits()) == vb.map(|v| v.to_bits())
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Compares two Java objects for equality, invoking a guest class's overridden
    /// `equals(Ljava/lang/Object;)Z` method when present.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::bridge) fn java_objects_equal_vm(
        a: Option<ObjectId>,
        b: Option<ObjectId>,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<bool, String> {
        if Self::java_objects_equal(heap, a, b) {
            return Ok(true);
        }
        let (Some(id_a), Some(id_b)) = (a, b) else {
            return Ok(false);
        };
        if heap.get_string_utf8(id_a).is_some() || heap.get_string_utf8(id_b).is_some() {
            return Ok(false);
        }
        let Some(cls_a) = heap
            .get(id_a)
            .and_then(|o| o.as_instance())
            .map(|i| i.class_name.clone())
        else {
            return Ok(false);
        };
        let Some(predecoded) = class_loader.find_method(&cls_a, "equals", "(Ljava/lang/Object;)Z")
        else {
            return Ok(false);
        };
        if predecoded.instructions.is_empty() || predecoded.class_name == "java/lang/Object" {
            return Ok(false);
        }

        Self::eval_vm_int_method(
            predecoded,
            &[JavaValue::Object(Some(id_a)), JavaValue::Object(Some(id_b))],
            0,
            heap,
            class_loader,
            scheduler,
            context,
            thread_idx,
        )
        .map(|v| v != 0)
    }

    /// Evaluates `key.hashCode()` for Hashtable bucketing (fast paths for null, String, Integer/Long, Object).
    pub(in crate::bridge) fn java_object_hashcode_vm(
        key: Option<ObjectId>,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<i32, String> {
        let Some(id) = key else {
            return Ok(0);
        };
        if let Some(s) = heap.get_string_utf8(id) {
            let h = s
                .encode_utf16()
                .fold(0i32, |acc, c| acc.wrapping_mul(31).wrapping_add(c as i32));
            return Ok(h);
        }
        let Some(cls_name) = heap
            .get(id)
            .and_then(|o| o.as_instance())
            .map(|i| i.class_name.clone())
        else {
            return Ok(id.0 as i32);
        };
        if cls_name == "java/lang/Integer" {
            return Ok(heap.get_field(id, "value").as_int().unwrap_or(id.0 as i32));
        }
        if cls_name == "java/lang/Long" {
            let v = heap.get_field(id, "value").as_long().unwrap_or(0) as u64;
            return Ok(((v ^ (v >> 32)) as u32) as i32);
        }
        let Some(predecoded) = class_loader.find_method(&cls_name, "hashCode", "()I") else {
            return Ok(0);
        };
        if predecoded.instructions.is_empty() || predecoded.class_name == "java/lang/Object" {
            return Ok(0);
        }
        Self::eval_vm_int_method(
            predecoded,
            &[JavaValue::Object(Some(id))],
            id.0 as i32,
            heap,
            class_loader,
            scheduler,
            context,
            thread_idx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_vm_int_method(
        predecoded: std::sync::Arc<j2me_core::vm::class_loader::PredecodedMethod>,
        locals: &[JavaValue],
        default_ret: i32,
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        scheduler: &mut Scheduler,
        context: &mut VmContext,
        thread_idx: usize,
    ) -> Result<i32, String> {
        std::thread_local! {
            static EVAL_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        }
        let depth = EVAL_DEPTH.with(|d| d.get());
        if depth >= 8 {
            return Ok(default_ret);
        }
        EVAL_DEPTH.with(|d| d.set(depth + 1));
        struct DepthGuard;
        impl Drop for DepthGuard {
            fn drop(&mut self) {
                EVAL_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
            }
        }
        let _guard = DepthGuard;

        let sentinel = j2me_core::vm::frame::Frame::new(
            "<native_equals_sentinel>".to_string(),
            "done".to_string(),
            "()V".to_string(),
            std::sync::Arc::new(vec![
                j2me_core::vm::instruction::Instruction::InvokeStatic {
                    class_name: "<native_equals_sentinel>".to_string(),
                    method_name: "done".to_string(),
                    descriptor: "()V".to_string(),
                },
            ]),
            1,
            4,
            Vec::new(),
            std::sync::Arc::new(std::collections::HashMap::new()),
        );
        let mut method_frame = j2me_core::vm::frame::Frame::new(
            predecoded.class_name.clone(),
            predecoded.name.clone(),
            predecoded.descriptor.clone(),
            std::sync::Arc::clone(&predecoded.instructions),
            predecoded.max_locals.max(locals.len().max(1)),
            predecoded.max_stack.max(4),
            predecoded.exception_table.clone(),
            std::sync::Arc::clone(&predecoded.pc_map),
        );
        method_frame.method_id = predecoded.method_id;
        for (idx, val) in locals.iter().enumerate() {
            method_frame.set_local(idx, *val);
        }

        let mut tmp_thread = j2me_core::threads::green_thread::GreenThread::new(
            j2me_core::threads::green_thread::ThreadId(u32::MAX),
            "equals-eval".to_string(),
            sentinel,
            None,
        );
        tmp_thread.strict_mode = context.strict_mode;
        tmp_thread.call_stack.push(method_frame);

        let mut slices = 0usize;
        const MAX_EQUALS_SLICES: usize = 200;
        while tmp_thread.call_stack.len() > 1 && slices < MAX_EQUALS_SLICES {
            slices += 1;
            let step = j2me_core::vm::interpreter::Interpreter::step_slice(
                &mut tmp_thread,
                class_loader,
                heap,
                5000,
            );
            match step {
                j2me_core::vm::interpreter::StepResult::Continue
                | j2me_core::vm::interpreter::StepResult::QuantumYield
                | j2me_core::vm::interpreter::StepResult::Yield
                | j2me_core::vm::interpreter::StepResult::MonitorEnter(_)
                | j2me_core::vm::interpreter::StepResult::MonitorExit(_) => {}
                j2me_core::vm::interpreter::StepResult::NativeCall(call) => {
                    let j2me_core::vm::interpreter::NativeCallData {
                        class_name,
                        method_name,
                        descriptor,
                        receiver,
                        args,
                    } = *call;
                    if class_name == "<native_equals_sentinel>" {
                        break;
                    }
                    match Self::dispatch(
                        &class_name,
                        &method_name,
                        &descriptor,
                        receiver,
                        &args,
                        heap,
                        class_loader,
                        scheduler,
                        context,
                        thread_idx,
                    ) {
                        Ok(Some(v)) => {
                            if let Some(f) = tmp_thread.call_stack.last_mut() {
                                f.push(v);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => return Err(e),
                    }
                }
                j2me_core::vm::interpreter::StepResult::UnhandledException(exc_id) => {
                    let exc_cls = heap
                        .get(exc_id)
                        .and_then(|o| o.as_instance())
                        .map(|i| i.class_name.clone())
                        .unwrap_or_else(|| "java/lang/RuntimeException".to_string());
                    return Err(format!("EXC:{}:{}", exc_cls, exc_id.0));
                }
                _ => return Ok(default_ret),
            }
        }

        if tmp_thread.call_stack.len() != 1 {
            return Ok(default_ret);
        }
        Ok(tmp_thread
            .call_stack
            .first_mut()
            .and_then(|f| f.pop_int().ok())
            .unwrap_or(default_ret))
    }
}

