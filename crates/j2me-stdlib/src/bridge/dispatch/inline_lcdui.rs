//! Zero-allocation inline fast paths for LCDUI / Nokia DirectGraphics hot calls.

use crate::bridge::context::VmContext;
use crate::bridge::native_bridge::NativeBridge;
use j2me_core::heap::object::{Heap, ObjectData, ObjectId};
use j2me_core::heap::value::JavaValue;
use j2me_core::vm::class_loader::ClassLoader;

impl NativeBridge {
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub(in crate::bridge) fn dispatch_inline_lcdui(
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        receiver: Option<ObjectId>,
        args: &[JavaValue],
        heap: &mut Heap,
        class_loader: &mut ClassLoader,
        context: &mut VmContext,
    ) -> Option<Result<Option<JavaValue>, String>> {
        if method_name == "repaint" && (descriptor == "()V" || descriptor == "(IIII)V") {
            if let Some(disp_id) = receiver.or(context.current_displayable) {
                if context.current_displayable == Some(disp_id) {
                    context.repaint_requested = true;
                    context.request_repaint(disp_id);
                }
            }
            return Some(Ok(None));
        }
        if class_name == "com/nokia/mid/ui/DirectUtils" && method_name == "getDirectGraphics" {
            let g_id = args
                .first()
                .and_then(|v| v.as_object().ok())
                .flatten()
                .unwrap_or(ObjectId(0));
            if let Some((&dg_id, _)) = context.dg_to_graphics.iter().find(|(_, &v)| v == g_id) {
                if matches!(heap.get(dg_id), Some(ObjectData::Instance(inst)) if inst.class_name == "com/nokia/mid/ui/DirectGraphics") {
                    return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
                }
            }
            let dg_id = heap.alloc_instance("com/nokia/mid/ui/DirectGraphics");
            context.dg_to_graphics.insert(dg_id, g_id);
            return Some(Ok(Some(JavaValue::Object(Some(dg_id)))));
        }
        if class_name == "javax/microedition/lcdui/Image" {
            match method_name {
                "getWidth" if args.is_empty() => {
                    let w = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.width)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(w))));
                }
                "getHeight" if args.is_empty() => {
                    let h = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.height)
                        .unwrap_or(1);
                    return Some(Ok(Some(JavaValue::Int(h))));
                }
                "isMutable" if args.is_empty() => {
                    let m = receiver
                        .and_then(|id| context.images.get(&id))
                        .map(|i| i.is_mutable)
                        .unwrap_or(false);
                    return Some(Ok(Some(JavaValue::Int(if m { 1 } else { 0 }))));
                }
                _ => {}
            }
        }
        if class_name == "javax/microedition/lcdui/Font" && args.is_empty() {
            match method_name {
                "getHeight" | "getBaselinePosition" => {
                    let font = if let Some(fid) = receiver {
                        let face = heap.get_field(fid, "face").as_int().unwrap_or(0);
                        let style = heap.get_field(fid, "style").as_int().unwrap_or(0);
                        let size = heap.get_field(fid, "size").as_int().unwrap_or(0);
                        crate::midp::lcdui::font::FontSpec::new(face, style, size)
                    } else {
                        crate::midp::lcdui::font::FontSpec::default()
                    };
                    let val = if method_name == "getHeight" {
                        font.get_height()
                    } else {
                        font.get_baseline_position()
                    };
                    return Some(Ok(Some(JavaValue::Int(val))));
                }
                "getStyle" => {
                    let style = receiver
                        .map(|fid| heap.get_field(fid, "style").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(style))));
                }
                "getSize" => {
                    let size = receiver
                        .map(|fid| heap.get_field(fid, "size").as_int().unwrap_or(0))
                        .unwrap_or(0);
                    return Some(Ok(Some(JavaValue::Int(size))));
                }
                _ => {}
            }
        }
        if matches!(
            class_name,
            "javax/microedition/lcdui/Graphics"
                | "javax/microedition/lcdui/Image"
                | "javax/microedition/lcdui/Font"
                | "com/nokia/mid/ui/DirectGraphics"
                | "javax/microedition/lcdui/game/Sprite"
                | "javax/microedition/lcdui/game/Layer"
                | "javax/microedition/lcdui/game/TiledLayer"
                | "javax/microedition/lcdui/game/LayerManager"
        ) {
            return Self::dispatch_lcdui_graphics(
                class_name,
                class_name,
                method_name,
                descriptor,
                receiver,
                args,
                heap,
                class_loader,
                context,
            );
        }
        None
    }
}
